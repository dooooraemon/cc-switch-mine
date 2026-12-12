import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { CHECKBOX_CLASS, V7Dialog } from "@/components/mcp/formBits";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";

/** 一个等待用户确认的同名冲突项 */
export interface ResyncConflictItem {
  app: AppId;
  directory: string;
  skillName: string;
  reason: string;
}

export interface SkillsResyncConflictDialogProps {
  open: boolean;
  conflicts: ResyncConflictItem[];
  selectedKeys: ReadonlySet<string>;
  pending: boolean;
  onSelectedChange: (next: Set<string>) => void;
  onSkip: () => void;
  onConfirm: () => void;
}

/** 冲突项在整个弹窗生命周期内的稳定标识 */
export const resyncConflictKey = (app: string, directory: string) =>
  `${app}\u0000${directory}`;

/** 「立即重新同步」发现目标目录已有同名但内容不同的 Skill 时，汇总勾选后强制替换。 */
export function SkillsResyncConflictDialog({
  open,
  conflicts,
  selectedKeys,
  pending,
  onSelectedChange,
  onSkip,
  onConfirm,
}: SkillsResyncConflictDialogProps) {
  const { t } = useTranslation();
  const selectAllRef = useRef<HTMLInputElement>(null);
  const selectedCount = selectedKeys.size;
  const allSelected =
    conflicts.length > 0 && selectedCount === conflicts.length;
  const partiallySelected = selectedCount > 0 && !allSelected;

  useEffect(() => {
    if (selectAllRef.current) {
      selectAllRef.current.indeterminate = partiallySelected;
    }
  }, [partiallySelected, open]);

  const toggle = (key: string) => {
    if (pending) return;
    const next = new Set(selectedKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    onSelectedChange(next);
  };

  const toggleAll = () => {
    if (pending) return;
    onSelectedChange(
      allSelected
        ? new Set()
        : new Set(
            conflicts.map((item) =>
              resyncConflictKey(item.app, item.directory),
            ),
          ),
    );
  };

  return (
    <V7Dialog
      open={open}
      width={520}
      className="overflow-y-auto"
      onOpenChange={(next) => {
        if (!next && !pending) onSkip();
      }}
    >
      <div className="flex flex-col gap-1.5">
        <DialogTitle className="text-section [overflow-wrap:anywhere]">
          {t("skills.storageSheet.conflictTitle", {
            count: conflicts.length,
          })}
        </DialogTitle>
        <DialogDescription className="text-body text-fg-2">
          {t("skills.storageSheet.conflictBody")}
        </DialogDescription>
      </div>

      <label className="flex cursor-pointer items-center gap-2 text-body font-medium text-fg-1 has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60">
        <input
          ref={selectAllRef}
          type="checkbox"
          className={CHECKBOX_CLASS}
          checked={allSelected}
          disabled={pending}
          onChange={toggleAll}
        />
        <span>
          {t("skills.storageSheet.conflictSelectAll", {
            selected: selectedCount,
            total: conflicts.length,
          })}
        </span>
      </label>

      <ul
        aria-label={t("skills.storageSheet.conflictListAria")}
        className="m-0 flex max-h-60 min-h-0 flex-auto list-none flex-col divide-y divide-border overflow-y-auto rounded-control border border-border p-0"
      >
        {conflicts.map((item) => {
          const key = resyncConflictKey(item.app, item.directory);
          return (
            <li key={key} className="px-3 py-2">
              <label className="flex cursor-pointer items-center gap-2.5 has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60">
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={selectedKeys.has(key)}
                  disabled={pending}
                  aria-label={t("skills.storageSheet.conflictItemAria", {
                    app: APP_DISPLAY_NAME[item.app] ?? item.app,
                    directory: item.directory,
                  })}
                  onChange={() => toggle(key)}
                />
                <AppGlyph app={item.app} size={16} />
                <span className="shrink-0 text-body text-fg-1">
                  {APP_DISPLAY_NAME[item.app] ?? item.app}
                </span>
                <span className="min-w-0 truncate text-body font-medium text-fg-1">
                  {item.skillName}
                </span>
                <code
                  className="ms-auto min-w-0 truncate font-mono text-caption text-fg-2"
                  title={item.reason}
                >
                  {item.directory}
                </code>
              </label>
            </li>
          );
        })}
      </ul>

      <div className="flex flex-wrap justify-end gap-2 pt-1">
        <Button
          type="button"
          variant="neutral"
          size="regular"
          autoFocus
          disabled={pending}
          onClick={onSkip}
        >
          {t("skills.storageSheet.conflictSkip")}
        </Button>
        <Button
          type="button"
          variant="destructive"
          size="regular"
          disabled={pending || selectedCount === 0}
          onClick={onConfirm}
        >
          {pending && <Loader2 className="h-4 w-4 animate-spin" />}
          {pending
            ? t("skills.storageSheet.conflictReplacing")
            : t("skills.storageSheet.conflictReplace", {
                count: selectedCount,
              })}
        </Button>
      </div>
    </V7Dialog>
  );
}
