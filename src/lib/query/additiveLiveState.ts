import type { QueryClient } from "@tanstack/react-query";
import { appHas } from "@/config/appSpecs";
import type { AppId } from "@/lib/api/types";

/**
 * 累加式应用的「已添加」和「默认」都现读客户端文件：往客户端文件里加了、删了供应商
 * （列表上的添加 / 移除、深链接导入、托盘添加）之后都要重读，否则卡片会停在旧的分组里。
 */
export async function refreshAdditiveLiveState(
  queryClient: QueryClient,
  app: AppId,
): Promise<void> {
  if (appHas(app, "additive")) {
    await queryClient.invalidateQueries({ queryKey: ["providers", app] });
  }
}
