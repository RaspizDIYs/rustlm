"use client";

import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { changeRiotCache, startRiotClient } from "@/lib/tauri";

export function RiotCacheCard() {
  const [restore, setRestore] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  async function run(undo: boolean) {
    setBusy(true);
    setMessage("");
    try {
      await changeRiotCache(undo);
      const done = undo ? "Прежний кэш возвращён." : "Копия сохранена. Riot создаст новый кэш.";
      try {
        await startRiotClient();
        setMessage(done + " Проверьте вход в Riot Client.");
      } catch {
        setMessage(done + " Запустите Riot Client вручную.");
      }
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(false);
      setRestore(null);
    }
  }

  return (
    <Card>
      <CardHeader><CardTitle className="text-sm">Вход в Riot Client</CardTitle></CardHeader>
      <CardContent className="space-y-3">
        <p className="text-sm text-muted-foreground">
          Если окно входа долго загружается даже после перезапуска, попробуйте обновить кэш.
          Закройте игры и выйдите из Riot Client через значок в трее.
        </p>
        <div className="flex flex-wrap gap-2">
          <Button disabled={busy} onClick={() => setRestore(false)}>Обновить кэш</Button>
          <Button disabled={busy} variant="outline" onClick={() => setRestore(true)}>Вернуть прежний кэш</Button>
        </div>
        {message && <p role="status" className="text-sm">{message}</p>}
        <Dialog open={restore !== null} onOpenChange={open => { if (!open && !busy) setRestore(null); }}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{restore ? "Вернуть прежний кэш?" : "Создать новый кэш?"}</DialogTitle>
              <DialogDescription>
                {restore ? "Текущий кэш останется в отдельных папках. RustLM вернёт сохранённую копию."
                  : "RustLM переименует папки временного кэша. Настройки и данные входа сохранятся."}
                {" "}После этого откроется Riot Client.
              </DialogDescription>
            </DialogHeader>
            <DialogFooter>
              <Button variant="outline" disabled={busy} onClick={() => setRestore(null)}>Отмена</Button>
              <Button disabled={busy} onClick={() => run(restore === true)}>
                {busy ? "Подождите…" : restore ? "Вернуть кэш" : "Обновить кэш"}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </CardContent>
    </Card>
  );
}
