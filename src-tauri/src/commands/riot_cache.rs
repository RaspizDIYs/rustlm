use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn directory(path: &Path) -> Result<bool, String> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Err(format!("Обнаружена ссылка в {}", path.display()));
        }
    }
    if !info.is_dir() {
        return Err(format!("Ожидалась папка {}", path.display()));
    }
    Ok(true)
}

type Move = (PathBuf, PathBuf);

fn plan(roaming: &Path, local: &Path, restore: bool, stamp: u128) -> Result<Vec<Move>, String> {
    let mut moves = Vec::new();
    for (root, parent, names) in [
        (
            roaming,
            "Riot Client",
            &["Cache", "Code Cache", "GPUCache"][..],
        ),
        (local, "Riot Games/Riot Client", &["HttpCache"][..]),
    ] {
        let mut dir = root.to_owned();
        for part in parent.split('/') {
            dir.push(part);
            directory(&dir)?;
        }
        for name in names {
            let current = dir.join(name);
            let backup = dir.join(format!("{name}.rustlm-backup"));
            let exists = directory(&current)?;
            let saved = directory(&backup)?;
            if restore {
                if !saved {
                    continue;
                }
                if exists {
                    let newer = dir.join(format!("{name}.rustlm-after-{stamp}"));
                    if directory(&newer)? {
                        return Err("Папка для отката уже существует.".into());
                    }
                    moves.push((current.clone(), newer));
                }
                moves.push((backup, current));
            } else {
                if saved {
                    return Err("Уже есть резервная копия. Сначала верните прежний кэш.".into());
                }
                if exists {
                    moves.push((current, backup));
                }
            }
        }
    }
    if moves.is_empty() {
        return Err(if restore {
            "Нет копии кэша RustLM."
        } else {
            "Кэш Riot Client не найден."
        }
        .into());
    }
    Ok(moves)
}

fn apply(moves: &[Move]) -> Result<(), String> {
    for (i, (from, to)) in moves.iter().enumerate() {
        if let Err(e) = fs::rename(from, to) {
            let mut failed = Vec::new();
            for (original, moved) in moves[..i].iter().rev() {
                if fs::rename(moved, original).is_err() {
                    failed.push(moved.display().to_string());
                }
            }
            if !failed.is_empty() {
                return Err(format!(
                    "Неполный откат. Проверьте папки {}. {e}",
                    failed.join(", ")
                ));
            }
            return Err(format!("Не удалось переместить {}. {e}", from.display()));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn change_riot_cache(restore: bool) -> Result<(), String> {
    use std::time::SystemTime;
    let _guard = crate::services::client_action()
        .try_lock()
        .map_err(|_| "Дождитесь завершения входа или восстановления Riot Client.")?;
    if !cfg!(windows) {
        return Err("Доступно только в Windows.".into());
    }
    let roaming = dirs::config_dir().ok_or("Не найдена AppData/Roaming.")?;
    let local = dirs::data_local_dir().ok_or("Не найдена AppData/Local.")?;
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let moves = plan(&roaming, &local, restore, stamp)?;
    #[cfg(windows)]
    if !crate::services::riot_client::RiotClientService::checked_process_pids(&[
        "RiotClientServices.exe",
        "Riot Client.exe",
        "RiotClientUx.exe",
        "LeagueClient.exe",
        "LeagueClientUx.exe",
        "League of Legends.exe",
        "VALORANT.exe",
        "VALORANT-Win64-Shipping.exe",
        "RiotClientUxRender.exe",
        "RiotClientElectron.exe",
    ])
    .map_err(|_| "Не удалось проверить процессы Riot. Кэш не изменён.")?
    .is_empty()
    {
        return Err("Закройте игры и выйдите из Riot Client через значок в трее.".into());
    }
    apply(&moves)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn snapshot_sees_the_test_process() {
        let path = std::env::current_exe().unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        let pids =
            crate::services::riot_client::RiotClientService::checked_process_pids(&[name]).unwrap();
        assert!(pids.contains(&std::process::id()));
    }

    #[test]
    fn backup_restore_and_failure() {
        let root = std::env::temp_dir().join(format!(
            "rustlm-test-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let dirs = [
            "Riot Client/Cache",
            "Riot Client/Code Cache",
            "Riot Client/GPUCache",
            "Riot Games/Riot Client/HttpCache",
            "Riot Client/Network",
            "Riot Games/Riot Client/Data/Sessions",
        ];
        for dir in dirs {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("before"), "test").unwrap();
        }
        let mut moves = plan(&root, &root, false, 1).unwrap();
        assert_eq!(moves.len(), 4);
        moves[1].0 = root.join("missing");
        assert!(apply(&moves).is_err());
        assert!(root.join(dirs[0]).join("before").exists());
        apply(&plan(&root, &root, false, 1).unwrap()).unwrap();
        assert!(plan(&root, &root, false, 2).is_err());
        for dir in &dirs[..4] {
            assert!(!root.join(dir).exists());
        }
        for dir in &dirs[4..] {
            assert!(root.join(dir).join("before").exists());
        }
        fs::create_dir(root.join(dirs[0])).unwrap();
        fs::write(root.join(dirs[0]).join("after"), "test").unwrap();
        apply(&plan(&root, &root, true, 3).unwrap()).unwrap();
        assert!(root.join("Riot Client/Cache.rustlm-after-3/after").exists());
        for dir in dirs {
            assert!(root.join(dir).join("before").exists());
        }
        assert!(plan(&root, &root, true, 4).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
