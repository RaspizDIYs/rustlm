"use client";

import { useEffect, useState, useCallback, useRef } from "react";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { RefreshCw, Download, Cloud, CloudOff, Trash2, LogIn, LogOut, ShieldCheck, ShieldOff, Info } from "lucide-react";
import { WithTooltip } from "@/components/ui/with-tooltip";

import type { GoodLuckUser, SyncAccountData, SyncStatus } from "@/lib/tauri";
import { goodluckAvatarSrc } from "@/lib/goodluck-display";
import { RiotCacheCard } from "@/components/riot-cache-card";
import { TotpSetupDialog } from "@/components/totp-setup-dialog";
import { TotpVerifyDialog } from "@/components/totp-verify-dialog";
import { needsCloudTotpVerification } from "@/lib/cloud-totp";
import { toast } from "sonner";
import { VaultPanel } from "@/components/vault-panel";

export default function SettingsPage() {
  const [settingsError, setSettingsError] = useState("");
  const [savingSetting, setSavingSetting] = useState(false);
  const settingPending = useRef(false);
  const [hideLogins, setHideLogins] = useState(false);
  const [animations, setAnimations] = useState(true);
  const [autoAcceptMethod, setAutoAcceptMethod] = useState("Polling");
  const [autoUpdate, setAutoUpdate] = useState(true);
  const [minimizeToTray, setMinimizeToTray] = useState(false);
  const [autostart, setAutostart] = useState(false);
  const [autostartBackground, setAutostartBackground] = useState(false);

  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [updateAvailable, setUpdateAvailable] = useState<{ version: string; body?: string } | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);

  // GoodLuck integration state
  const [glUser, setGlUser] = useState<GoodLuckUser | null>(null);
  const [glSyncedAccounts, setGlSyncedAccounts] = useState<SyncAccountData[]>([]);
  const [glAutoSync, setGlAutoSync] = useState(false);
  const [glSyncing, setGlSyncing] = useState(false);
  const [glLoading, setGlLoading] = useState(false);
  const [glSyncStatus, setGlSyncStatus] = useState<string | null>(null);
  const [glAuthError, setGlAuthError] = useState<string | null>(null);

  // Cloud sync state
  const [cloudSyncStatus, setCloudSyncStatus] = useState<SyncStatus>({ type: "Disconnected" });
  const [cloudSyncing, setCloudSyncing] = useState(false);
  const [cloudDeleting, setCloudDeleting] = useState(false);
  const [totpCloudDialogOpen, setTotpCloudDialogOpen] = useState(false);
  const [needsCloudTotp, setNeedsCloudTotp] = useState(false);
  const pendingCloudAction = useRef<null | (() => Promise<void>)>(null);

  // TOTP 2FA state
  const [totpEnabled, setTotpEnabled] = useState(false);
  const [totpSetupOpen, setTotpSetupOpen] = useState(false);
  const [totpDisableCode, setTotpDisableCode] = useState("");
  const [totpDisabling, setTotpDisabling] = useState(false);

  const [cloudDeleteDialogOpen, setCloudDeleteDialogOpen] = useState(false);
  const [cloudDeleteTotpCode, setCloudDeleteTotpCode] = useState("");
  const [cloudDeleteSubmitting, setCloudDeleteSubmitting] = useState(false);

  const loadCloudState = useCallback(async () => {
    try {
      const { cloudGetStatus } = await import("@/lib/tauri");
      const status = await cloudGetStatus();
      setCloudSyncStatus(status);
    } catch {}
    try {
      const { totpGetStatus, cloudTotpSessionActive } = await import("@/lib/tauri");
      const enabled = await totpGetStatus();
      setTotpEnabled(enabled);
      const sessionOk = await cloudTotpSessionActive();
      setNeedsCloudTotp(enabled && !sessionOk);
    } catch {
      setTotpEnabled(false);
      setNeedsCloudTotp(false);
    }
  }, []);

  const runCloudSyncAfterTotpIfNeeded = useCallback(
    async (run: () => Promise<void>) => {
      if (await needsCloudTotpVerification()) {
        pendingCloudAction.current = run;
        setTotpCloudDialogOpen(true);
        return;
      }
      await run();
    },
    []
  );

  const loadGlState = useCallback(async () => {
    try {
      const { goodluckGetUser, goodluckGetSyncedAccounts, loadSetting } = await import("@/lib/tauri");
      const user = await goodluckGetUser();
      setGlUser(user);
      const autoSync = await loadSetting("GoodLuckAutoSync", false);
      setGlAutoSync(autoSync as boolean);
      if (user) {
        try {
          const synced = await goodluckGetSyncedAccounts();
          setGlSyncedAccounts(synced);
        } catch {
          // Server may not be reachable
        }
      }
    } catch {
      // Not in Tauri
    }
  }, []);

  const loadSettings = useCallback(async () => {
    try {
      const { loadSetting, getAutomationSettings, getAutostartEnabled, getAutostartBackground } = await import("@/lib/tauri");
      const results = await Promise.allSettled([
        loadSetting("HideLogins", false).then(setHideLogins),
        getAutomationSettings().then((settings) => setAutoAcceptMethod(settings.AutoAcceptMethod)),
        loadSetting("AutoUpdate", true).then(setAutoUpdate),
        loadSetting("MinimizeToTray", false).then(setMinimizeToTray),
        getAutostartEnabled().then(setAutostart),
        getAutostartBackground().then(setAutostartBackground),
        loadSetting("AnimationsEnabled", true).then(setAnimations),
      ]);
      if (results.some((r) => r.status === "rejected")) setSettingsError("Часть настроек не загружена. Откройте страницу ещё раз.");
    } catch {
      // Not in Tauri
    }
  }, []);

  useEffect(() => {
    loadSettings();
    loadGlState();
    loadCloudState();
  }, [loadSettings, loadGlState, loadCloudState]);

  // Listen for GoodLuck auth events (from deep link)
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { isTauri } = await import("@tauri-apps/api/core");
        if (!isTauri()) return;
        const { listen } = await import("@tauri-apps/api/event");
        const u1 = await listen<GoodLuckUser>("goodluck-auth-success", (e) => {
          setGlAuthError(null);
          setGlUser(e.payload);
          setGlLoading(false);
          void loadGlState();
          void loadCloudState();
        });
        const u2 = await listen<string>("goodluck-auth-error", (e) => {
          setGlAuthError(e.payload);
          setGlLoading(false);
        });
        const u3 = await listen<GoodLuckUser>("goodluck-profile-updated", (e) => {
          setGlUser(e.payload);
          loadGlState();
        });
        const u4 = await listen("goodluck-logged-out", () => {
          setGlUser(null);
          setGlSyncedAccounts([]);
          setGlAuthError(null);
          setGlSyncStatus(null);
          setGlLoading(false);
          setTotpCloudDialogOpen(false);
          pendingCloudAction.current = null;
          void loadGlState();
          void loadCloudState();
        });
        const u5 = await listen("cloud-sync-complete", () => {
          void loadSettings();
          void loadCloudState();
        });
        const u6 = await listen("cloud-totp-required", () => {
          void loadCloudState();
        });
        unlisten = () => { u1(); u2(); u3(); u4(); u5(); u6(); };
        if (disposed) unlisten();
      } catch { }
    })();
    return () => { disposed = true; unlisten?.(); };
  }, [loadGlState, loadCloudState, loadSettings]);

  const handleGlLogin = async () => {
    setGlAuthError(null);
    setGlLoading(true);
    try {
      const { goodluckLogin } = await import("@/lib/tauri");
      await goodluckLogin();
    } catch {
      setGlLoading(false);
    }
  };

  const handleGlLogout = async () => {
    try {
      const { goodluckLogout } = await import("@/lib/tauri");
      await goodluckLogout();
      setGlUser(null);
      setGlSyncedAccounts([]);
    } catch { }
  };

  const handleGlProfileAndAccountsSync = async () => {
    setGlSyncing(true);
    setGlSyncStatus(null);
    try {
      const { goodluckRefreshProfile, goodluckGetSyncedAccounts, goodluckSyncAccounts } = await import("@/lib/tauri");
      const u = await goodluckRefreshProfile();
      setGlUser(u);
      const result = await goodluckSyncAccounts();
      setGlSyncStatus(
        `Профиль обновлён. Riot в GoodLuck: ${result.created} новых, ${result.updated} обновлено, ${result.skipped} пропущено`
      );
      try {
        const synced = await goodluckGetSyncedAccounts();
        setGlSyncedAccounts(synced);
      } catch { }
      await loadGlState();
    } catch (e) {
      setGlSyncStatus(`Ошибка: ${String(e)}`);
    } finally {
      setGlSyncing(false);
    }
  };

  const save = async (key: string, value: unknown) => {
    const previous: Record<string, unknown> = {HideLogins: hideLogins, AutoAcceptMethod: autoAcceptMethod,
      AutoUpdate: autoUpdate, MinimizeToTray: minimizeToTray, GoodLuckAutoSync: glAutoSync, AnimationsEnabled: animations};
    const restore = () => {
      const old = previous[key];
      switch (key) {
        case "HideLogins": setHideLogins(Boolean(old)); break;
        case "AutoAcceptMethod": setAutoAcceptMethod(String(old)); break;
        case "AutoUpdate": setAutoUpdate(Boolean(old)); break;
        case "MinimizeToTray": setMinimizeToTray(Boolean(old)); break;
        case "GoodLuckAutoSync": setGlAutoSync(Boolean(old)); break;
        case "AnimationsEnabled": setAnimations(Boolean(old)); document.documentElement.dataset.animations = old ? "on" : "off"; break;
      }
    };
    if (settingPending.current) { restore(); return; }
    settingPending.current = true;
    setSavingSetting(true);
    setSettingsError("");
    try {
      const { saveSetting } = await import("@/lib/tauri");
      await saveSetting(key, value);
    } catch {
      restore();
      setSettingsError("Изменение не сохранено. Повторите попытку.");
    } finally { settingPending.current = false; setSavingSetting(false); }
  };

  const handleCheckUpdate = async () => {
    setChecking(true);
    setUpdateStatus(null);
    setUpdateAvailable(null);
    try {
      const { checkForUpdate } = await import("@/lib/tauri");
      const result = await checkForUpdate();
      if (result.available && result.version) {
        setUpdateAvailable({ version: result.version, body: result.body });
      } else {
        setUpdateStatus("Вы используете последнюю версию");
      }
    } catch {
      setUpdateStatus("Не удалось проверить обновления");
    } finally {
      setChecking(false);
    }
  };

  const handleInstallUpdate = async () => {
    setInstalling(true);
    try {
      const { installUpdate } = await import("@/lib/tauri");
      await installUpdate();
    } catch {
      setUpdateStatus("Ошибка установки обновления");
      setInstalling(false);
    }
  };

  return (
    <div className="space-y-3">
      <h1 className="text-lg font-semibold">Настройки</h1>
      {settingsError && <p role="alert" className="text-xs text-destructive">{settingsError}</p>}

      <div className="grid items-start gap-3 xl:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="text-sm">Интерфейс</CardTitle>
          </CardHeader>
          <CardContent className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs">Анимации</span>
              <Switch
                aria-label="Анимации"
                disabled={savingSetting}
                checked={animations}
                onCheckedChange={(enabled) => {
                  setAnimations(enabled);
                  document.documentElement.dataset.animations = enabled ? "on" : "off";
                  save("AnimationsEnabled", enabled);
                }}
              />
            </div>
            <div className="flex items-center justify-between gap-3">
              <div className="min-w-0">
                <span className="text-xs">Починить отображение</span>
                <p className="text-[10px] leading-tight text-muted-foreground">
                  Если окно пустое или пишет «This page couldn't load» — сброс кэша WebView2 с перезапуском.
                </p>
              </div>
              <Button
                size="sm"
                variant="outline"
                disabled={savingSetting}
                onClick={async () => {
                  if (!window.confirm("Приложение перезапустится. Продолжить?")) return;
                  try {
                    const { repairWebviewCache } = await import("@/lib/tauri");
                    await repairWebviewCache();
                  } catch (e) {
                    toast.error(String(e));
                  }
                }}
              >
                Сбросить
              </Button>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-xs">Скрывать логины</span>
              <Switch
                aria-label="Скрывать логины"
                disabled={savingSetting}
                checked={hideLogins}
                onCheckedChange={(v) => {
                  setHideLogins(v);
                  save("HideLogins", v);
                }}
              />
            </div>
            <div className="flex items-center justify-between">
              <span className="text-xs">Сворачивать в трей</span>
              <Switch
                aria-label="Сворачивать в трей"
                disabled={savingSetting}
                checked={minimizeToTray}
                onCheckedChange={(v) => {
                  setMinimizeToTray(v);
                  save("MinimizeToTray", v);
                }}
              />
            </div>
            <div className="flex items-center justify-between">
              <span className="text-xs">Запускать вместе с Windows</span>
              <Switch
                aria-label="Запускать вместе с Windows"
                disabled={savingSetting}
                checked={autostart}
                onCheckedChange={async (v) => {
                  setAutostart(v);
                  if (!v) setAutostartBackground(false);
                  try {
                    const { setAutostartEnabled } = await import("@/lib/tauri");
                    await setAutostartEnabled(v);
                  } catch { setAutostart(autostart); setAutostartBackground(autostartBackground); setSettingsError("Не удалось изменить автозапуск."); }
                }}
              />
            </div>
            {autostart && (
              <div className="flex items-center justify-between pl-4">
                <span className="text-xs text-muted-foreground">Запускать в фоне</span>
                <Switch
                  aria-label="Запускать в фоне"
                disabled={savingSetting}
                checked={autostartBackground}
                  onCheckedChange={async (v) => {
                    setAutostartBackground(v);
                    try {
                      const { setAutostartBackground } = await import("@/lib/tauri");
                      await setAutostartBackground(v);
                    } catch { setAutostartBackground(autostartBackground); setSettingsError("Не удалось изменить фоновый запуск."); }
                  }}
                />
              </div>
            )}
          </CardContent>
        </Card>

        <RiotCacheCard />

        <Card>
          <CardHeader>
            <CardTitle className="text-sm">Авто-принятие</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="flex items-center justify-between">
              <span className="text-xs">Метод</span>
              <Select
                disabled={savingSetting}
                value={autoAcceptMethod}
                onValueChange={(v) => {
                  if (v) {
                    setAutoAcceptMethod(v);
                    save("AutoAcceptMethod", v);
                  }
                }}
              >
                <SelectTrigger aria-label="Метод автопринятия" className="w-[200px]">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="WebSocket">WebSocket</SelectItem>
                  <SelectItem value="Polling">Polling</SelectItem>
                  <SelectItem value="UIA">UIA</SelectItem>
                </SelectContent>
              </Select>
            </div>
            <div className="mt-2 space-y-1 text-xs leading-normal text-muted-foreground">
              {autoAcceptMethod === "WebSocket" && (<p><strong>WebSocket:</strong> получает сигнал от клиента сразу после нахождения игры — основной способ для обычного использования.</p>)}
              {autoAcceptMethod === "Polling" && (<p><strong>Polling:</strong> регулярно спрашивает клиент, найдена ли игра — резервный способ при сбоях WebSocket.</p>)}
              {autoAcceptMethod === "UIA" && (<p><strong>UIA:</strong> нажимает доступную кнопку «Принять» в открытом окне League средствами Windows — используйте, если приём через API не подходит.</p>)}

            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="text-sm flex items-center gap-2">
              <Cloud className="h-4 w-4" />
              Интеграция GoodLuck
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-3">
            {glAuthError && (
              <p className="text-xs text-destructive whitespace-pre-wrap wrap-break-words">{glAuthError}</p>
            )}
            {glUser ? (
              <>
                {/* Connected user info */}
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="flex min-w-0 items-center gap-2">
                    {goodluckAvatarSrc(glUser) ? (
                      <img
                        src={goodluckAvatarSrc(glUser)}
                        alt=""
                        className="h-8 w-8 shrink-0 rounded-full"
                        onError={(e) => { (e.target as HTMLImageElement).style.display = "none"; }}
                      />
                    ) : (
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary/20">
                        <Cloud className="h-4 w-4 text-primary" />
                      </div>
                    )}
                    <div className="min-w-0">
                      <div className="truncate text-xs font-medium">{glUser.display_name}</div>
                      <div className="text-xs text-muted-foreground">Подключено</div>
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-wrap items-center justify-end gap-1">
                    <label className="mr-3 flex items-center gap-2 text-xs text-muted-foreground">
                      Автосинхронизация
                      <Switch
                        aria-label="Автосинхронизация GoodLuck"
                        disabled={savingSetting}
                        checked={glAutoSync}
                        onCheckedChange={(v) => {
                          setGlAutoSync(v);
                          save("GoodLuckAutoSync", v);
                        }}
                      />
                    </label>
                    <WithTooltip label="Обновить профиль (ник, аватар) и синхронизировать Riot-аккаунты с GoodLuck">
                      <Button
                        variant="outline"
                        size="icon"
                        className="h-7 w-7"
                        onClick={handleGlProfileAndAccountsSync}
                        disabled={glSyncing}
                        aria-label="Синхронизация с GoodLuck"
                      >
                        <RefreshCw className={`h-4 w-4 ${glSyncing ? "animate-spin" : ""}`} />
                      </Button>
                    </WithTooltip>
                    <WithTooltip label="Выйти из GoodLuck">
                      <Button
                        variant="outline"
                        size="icon"
                        className="h-7 w-7"
                        onClick={handleGlLogout}
                        disabled={glSyncing}
                        aria-label="Выйти из GoodLuck"
                      >
                        <LogOut className="h-4 w-4" />
                      </Button>
                    </WithTooltip>
                  </div>
                </div>

                {/* Cloud synced accounts */}
                {glSyncedAccounts.length > 0 && (
                  <div className="rounded-md border border-border p-3 space-y-2">
                    <div className="text-xs text-muted-foreground font-medium">
                      Аккаунты в облаке ({glSyncedAccounts.length})
                    </div>
                    {glSyncedAccounts.map((acc, i) => (
                      <div key={i} className="flex items-center gap-2 text-xs">
                        <Cloud className="h-3 w-3 text-primary/60" />
                        <span className="truncate">{acc.riot_id || acc.summoner_name || "—"}</span>
                        {acc.server && (
                          <span className="text-xs text-muted-foreground">{acc.server}</span>
                        )}
                      </div>
                    ))}
                  </div>
                )}

                {/* Sync status */}
                {glSyncStatus && (
                  <p className="text-xs text-muted-foreground">{glSyncStatus}</p>
                )}
              </>
            ) : (
              <div className="flex flex-col items-center gap-3 py-2">
                <CloudOff className="h-8 w-8 text-muted-foreground/50" />
                <p className="text-xs text-muted-foreground text-center">
                  Подключите аккаунт GoodLuck для синхронизации Riot-аккаунтов в облаке
                </p>
                <WithTooltip label={glLoading ? "Открываю браузер…" : "Войти через GoodLuck"}>
                  <Button
                    size="icon"
                    className="h-10 w-10"
                    onClick={handleGlLogin}
                    disabled={glLoading}
                    aria-label="Войти через GoodLuck"
                  >
                    <LogIn className={`h-5 w-5 ${glLoading ? "opacity-50" : ""}`} />
                  </Button>
                </WithTooltip>
              </div>
            )}
          </CardContent>
        </Card>

        <VaultPanel authorize={runCloudSyncAfterTotpIfNeeded} status={cloudSyncStatus} onDelete={()=>{setCloudDeleteTotpCode("");setCloudDeleteDialogOpen(true);}} />

        {glUser && (
        <Card>
            <CardHeader>
              <CardTitle className="text-sm flex items-center gap-2">
                <ShieldCheck className="h-4 w-4" />
                Двухфакторная аутентификация
              </CardTitle>
            </CardHeader>
            <CardContent className="space-y-3">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2">
                  {totpEnabled ? (
                    <ShieldCheck className="h-4 w-4 text-green-500" />
                  ) : (
                    <ShieldOff className="h-4 w-4 text-muted-foreground" />
                  )}
                  <span className="text-xs">
                    {totpEnabled ? "2FA включена" : "2FA отключена"}
                  </span>
                </div>
                {totpEnabled ? (
                  <div className="flex items-center gap-2">
                    <Button variant="outline" size="sm" onClick={() => setTotpCloudDialogOpen(true)}>
                      Код для облака
                    </Button>
                    <input
                      type="text"
                      placeholder="Код"
                      value={totpDisableCode}
                      onChange={(e) => setTotpDisableCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
                      className="w-20 h-8 px-2 text-center text-xs font-mono rounded-md border border-input bg-transparent"
                    />
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={totpDisableCode.length !== 6 || totpDisabling}
                      onClick={async () => {
                        setTotpDisabling(true);
                        try {
                          const { totpDisable } = await import("@/lib/tauri");
                          await totpDisable(totpDisableCode);
                          setTotpEnabled(false);
                          setTotpDisableCode("");
                          toast.success("2FA отключена");
                        } catch (e) {
                          toast.error(`Неверный код: ${e}`);
                        } finally {
                          setTotpDisabling(false);
                        }
                      }}
                    >
                      Отключить
                    </Button>
                  </div>
                ) : (
                  <Button size="sm" onClick={() => setTotpSetupOpen(true)}>
                    Настроить 2FA
                  </Button>
                )}
              </div>
              <p className="text-xs text-muted-foreground">
                {totpEnabled
                  ? "Для доступа к облачному хранилищу потребуется код из Google Authenticator"
                  : "Добавьте дополнительный уровень защиты для облачного хранилища"}
              </p>
            </CardContent>
          </Card>
        )}

        <Dialog
          open={cloudDeleteDialogOpen}
          onOpenChange={(open) => {
            setCloudDeleteDialogOpen(open);
            if (!open) setCloudDeleteTotpCode("");
          }}
        >
          <DialogContent className="sm:max-w-md" showCloseButton={true}>
            <DialogHeader>
              <DialogTitle>Удалить данные из облака?</DialogTitle>
              <DialogDescription>
                Все сохранённые в облаке аккаунты будут безвозвратно удалены с сервера. Локальные аккаунты в приложении останутся.
              </DialogDescription>
            </DialogHeader>
            {totpEnabled && (
              <div className="space-y-2">
                <p className="text-xs text-muted-foreground">
                  Введите код из Authenticator для подтверждения.
                </p>
                <Input
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  placeholder="000000"
                  maxLength={6}
                  className="font-mono text-center text-lg tracking-widest"
                  value={cloudDeleteTotpCode}
                  onChange={(e) => setCloudDeleteTotpCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
                />
              </div>
            )}
            <DialogFooter className="gap-2 sm:gap-0">
              <Button
                type="button"
                variant="outline"
                onClick={() => setCloudDeleteDialogOpen(false)}
                disabled={cloudDeleteSubmitting}
              >
                Отмена
              </Button>
              <Button
                type="button"
                variant="destructive"
                disabled={
                  cloudDeleteSubmitting ||
                  (totpEnabled && cloudDeleteTotpCode.length !== 6)
                }
                onClick={async () => {
                  setCloudDeleteSubmitting(true);
                  try {
                    if (totpEnabled) {
                      const { totpValidate } = await import("@/lib/tauri");
                      await totpValidate(cloudDeleteTotpCode);
                    }
                    setCloudDeleting(true);
                    const { cloudDeleteData } = await import("@/lib/tauri");
                    await cloudDeleteData();
                    toast.success("Данные удалены с сервера");
                    setCloudDeleteDialogOpen(false);
                    setCloudDeleteTotpCode("");
                    loadCloudState();
                  } catch (e) {
                    toast.error(`Не удалось удалить: ${e}`);
                  } finally {
                    setCloudDeleting(false);
                    setCloudDeleteSubmitting(false);
                  }
                }}
              >
                {cloudDeleteSubmitting ? "Удаление…" : "Удалить навсегда"}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>

        <TotpSetupDialog
          open={totpSetupOpen}
          onOpenChange={setTotpSetupOpen}
          onComplete={() => {
            setTotpEnabled(true);
            loadCloudState();
          }}
        />

        <TotpVerifyDialog
          open={totpCloudDialogOpen}
          onOpenChange={(open) => {
            setTotpCloudDialogOpen(open);
            if (!open) {
              pendingCloudAction.current = null;
            }
          }}
          cloudHint
          onVerified={async () => {
            const fn = pendingCloudAction.current;
            pendingCloudAction.current = null;
            await loadCloudState();
            if (fn) {
              await fn();
            }
          }}
        />

        <Card>
          <CardHeader>
            <CardTitle className="text-sm">Обновления</CardTitle>
          </CardHeader>
          <CardContent className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs">Автоматические обновления</span>
              <Switch
                aria-label="Автообновление"
                disabled={savingSetting}
                checked={autoUpdate}
                onCheckedChange={(v) => {
                  setAutoUpdate(v);
                  save("AutoUpdate", v);
                }}
              />
            </div>
            <div className="flex items-center justify-between">
              <span className="text-xs">
                {updateAvailable
                  ? `Доступна версия ${updateAvailable.version}`
                  : updateStatus ?? "Проверить обновления"}
              </span>
              {updateAvailable ? (
                <Button size="sm" onClick={handleInstallUpdate} disabled={installing}>
                  <Download className="h-3.5 w-3.5 mr-1" />
                  {installing ? "Установка..." : "Установить"}
                </Button>
              ) : (
                <Button variant="outline" size="sm" onClick={handleCheckUpdate} disabled={checking}>
                  <RefreshCw className={`h-3.5 w-3.5 mr-1 ${checking ? "animate-spin" : ""}`} />
                  {checking ? "Проверка..." : "Проверить"}
                </Button>
              )}
            </div>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
