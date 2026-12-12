import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  useIsResyncingSkills,
  useOverwriteResyncSkillConflicts,
  useResyncSkillsToApps,
} from "@/hooks/useSkills";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type {
  SkillAppSyncOutcome,
  SkillResyncConflictTarget,
} from "@/lib/api/skills";
import type { AppId } from "@/lib/api/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  resyncConflictKey,
  type ResyncConflictItem,
  type SkillsResyncConflictDialogProps,
} from "./SkillsResyncConflictDialog";

const appName = (app: string) => APP_DISPLAY_NAME[app as AppId] ?? app;

/** 有错误的 outcome（整个应用失败或部分 Skill 失败），不含仅因冲突而 not ok 的应用 */
const failureOutcomes = (outcomes: SkillAppSyncOutcome[]) =>
  outcomes.filter(
    (outcome) =>
      !outcome.ok &&
      (Boolean(outcome.error) || (outcome.failedSkills ?? []).length > 0),
  );

interface ConflictState {
  conflicts: ResyncConflictItem[];
  nonConflictOutcomes: SkillAppSyncOutcome[];
}

/** 「立即重新同步」：按当前同步方式把已启用的 Skill 重新写到各应用，结果用 toast 报告。
 *  遇到目标目录同名冲突时打开勾选确认弹窗，确认后只覆盖勾选项。
 *  Skills 页 ⋯ 菜单和「存储与同步」对话框共用。 */
export function useSkillsResync() {
  const { t } = useTranslation();
  const resyncMutation = useResyncSkillsToApps();
  const overwriteMutation = useOverwriteResyncSkillConflicts();
  // 菜单和对话框各有一个 mutation 实例，进行中状态按 mutationKey 合并
  const isPending =
    useIsResyncingSkills() ||
    resyncMutation.isPending ||
    overwriteMutation.isPending;
  const [conflictState, setConflictState] = useState<ConflictState | null>(
    null,
  );
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());

  const describeFailures = (
    outcomes: SkillAppSyncOutcome[],
    extraDescription?: string,
  ) => {
    const failed = failureOutcomes(outcomes);
    if (failed.length === 0) return false;
    const details = [
      ...outcomes.flatMap((outcome) =>
        outcome.error
          ? [`${appName(outcome.app)}: ${outcome.error}`]
          : (outcome.failedSkills ?? []).map(
              (skill) =>
                `${appName(outcome.app)} · ${t(
                  "skills.storageSheet.resyncSkillItem",
                  { directory: skill.directory, error: skill.error },
                )}`,
            ),
      ),
    ];
    if (extraDescription) details.push(extraDescription);
    toast.warning(
      t("skills.storageSheet.resyncPartial", {
        count: failed.length,
        apps: failed
          .map((outcome) => appName(outcome.app))
          .join(t("mcpPage.listSeparator")),
      }),
      { description: details.join("\n"), closeButton: true },
    );
    return true;
  };

  const reportResync = (outcomes: SkillAppSyncOutcome[]) => {
    if (!describeFailures(outcomes)) {
      toast.success(t("skills.storageSheet.resyncDone"), { closeButton: true });
    }
  };

  const closeConflictDialog = () => {
    setConflictState(null);
    setSelectedKeys(new Set());
  };

  const resync = async () => {
    if (isPending) return;
    try {
      const outcomes = await resyncMutation.mutateAsync();
      const conflicts = outcomes.flatMap((outcome) =>
        (outcome.conflicts ?? []).map((conflict) => ({
          app: outcome.app as AppId,
          directory: conflict.directory,
          skillName: conflict.skillName,
          reason: conflict.reason,
        })),
      );
      if (conflicts.length === 0) {
        reportResync(outcomes);
        return;
      }
      setConflictState({
        conflicts,
        nonConflictOutcomes: failureOutcomes(outcomes),
      });
      setSelectedKeys(
        new Set(
          conflicts.map((conflict) =>
            resyncConflictKey(conflict.app, conflict.directory),
          ),
        ),
      );
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    }
  };

  const skipConflicts = () => {
    if (!conflictState || overwriteMutation.isPending) return;
    const skipped = conflictState.conflicts.length;
    const keptNote = t("skills.storageSheet.resyncConflictsKept", {
      count: skipped,
    });
    const reported = describeFailures(
      conflictState.nonConflictOutcomes,
      keptNote,
    );
    if (!reported) {
      toast.warning(
        t("skills.storageSheet.resyncConflictsSkipped", { count: skipped }),
        { closeButton: true },
      );
    }
    closeConflictDialog();
  };

  const confirmOverwrite = async () => {
    if (!conflictState || overwriteMutation.isPending) return;
    const targets: SkillResyncConflictTarget[] = conflictState.conflicts
      .filter((conflict) =>
        selectedKeys.has(resyncConflictKey(conflict.app, conflict.directory)),
      )
      .map((conflict) => ({
        app: conflict.app,
        directory: conflict.directory,
      }));
    if (targets.length === 0) return;

    const skipped = conflictState.conflicts.length - targets.length;
    try {
      const outcomes = await overwriteMutation.mutateAsync(targets);
      const failures = [
        ...conflictState.nonConflictOutcomes,
        ...failureOutcomes(outcomes),
      ];
      closeConflictDialog();
      if (failures.length === 0) {
        if (skipped === 0) {
          toast.success(t("skills.storageSheet.resyncDone"), {
            closeButton: true,
          });
        } else {
          toast.warning(
            t("skills.storageSheet.resyncReplacedWithSkipped", {
              replaced: targets.length,
              skipped,
            }),
            { closeButton: true },
          );
        }
        return;
      }
      describeFailures(
        failures,
        skipped > 0
          ? t("skills.storageSheet.resyncConflictsKept", { count: skipped })
          : undefined,
      );
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    }
  };

  const conflictDialogProps: SkillsResyncConflictDialogProps = {
    open: conflictState !== null,
    conflicts: conflictState?.conflicts ?? [],
    selectedKeys,
    pending: overwriteMutation.isPending,
    onSelectedChange: setSelectedKeys,
    onSkip: skipConflicts,
    onConfirm: () => void confirmOverwrite(),
  };

  return { resync, isPending, conflictDialogProps };
}
