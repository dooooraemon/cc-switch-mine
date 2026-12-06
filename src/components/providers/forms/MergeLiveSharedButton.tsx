import { useState } from "react";
import { useTranslation } from "react-i18next";
import { FileDown } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { providersApi } from "@/lib/api/providers";

interface MergeLiveSharedButtonProps {
  appId: "claude" | "codex" | "agy";
  target?: "auth" | "config";
  currentValue: string;
  onMerged: (nextValue: string) => void;
  disabled?: boolean;
}

export function MergeLiveSharedButton({
  appId,
  target,
  currentValue,
  onMerged,
  disabled = false,
}: MergeLiveSharedButtonProps) {
  const { t } = useTranslation();
  const [loading, setLoading] = useState(false);

  const handleClick = async () => {
    if (loading) return;
    setLoading(true);
    try {
      const merged = await providersApi.mergeLiveSharedConfig(
        appId,
        currentValue,
        target,
      );
      if (merged.trim() === currentValue.trim()) {
        toast.info(t("provider.mergeLiveSharedNoChanges"));
      } else {
        onMerged(merged);
        toast.success(t("provider.mergeLiveSharedSuccess"));
      }
    } catch (error) {
      const message =
        typeof error === "string"
          ? error
          : error instanceof Error
            ? error.message
            : t("provider.mergeLiveSharedError");
      toast.error(message);
    } finally {
      setLoading(false);
    }
  };

  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      disabled={disabled || loading}
      onClick={handleClick}
      className="h-7 gap-1.5 px-2.5 text-xs"
    >
      <FileDown className="h-3.5 w-3.5" />
      <span>
        {loading
          ? t("provider.mergeLiveSharedLoading")
          : t("provider.mergeLiveShared")}
      </span>
    </Button>
  );
}
