import { invoke } from "@tauri-apps/api/core";
import type { AppId } from "./types";

export interface ModelProbeResult {
  model: string;
  success: boolean;
  latencyMs: number | null;
  httpStatus: number | null;
  message: string;
  errorKind?: string | null;
}

export interface ProbeModelsForConfigParams {
  baseUrl: string;
  apiKey: string;
  models: string[];
  appType?: AppId;
  impersonateClaudeCode?: boolean;
  apiFormat?: string;
  isFullUrl?: boolean;
  apiKeyField?: string;
  customUserAgent?: string;
  requestHeaders?: Record<string, string>;
  concurrency?: number;
  timeoutSecs?: number;
}

export interface ProbeProviderModelsParams {
  appType: AppId;
  providerId: string;
  models: string[];
  concurrency?: number;
  timeoutSecs?: number;
}

export async function probeModelsForConfig(
  params: ProbeModelsForConfigParams,
): Promise<ModelProbeResult[]> {
  return invoke<ModelProbeResult[]>("probe_models_for_config", {
    baseUrl: params.baseUrl,
    apiKey: params.apiKey,
    models: params.models,
    appType: params.appType,
    impersonateClaudeCode: params.impersonateClaudeCode,
    apiFormat: params.apiFormat,
    isFullUrl: params.isFullUrl,
    apiKeyField: params.apiKeyField,
    customUserAgent: params.customUserAgent,
    requestHeaders: params.requestHeaders,
    concurrency: params.concurrency,
    timeoutSecs: params.timeoutSecs,
  });
}

export async function probeProviderModels(
  params: ProbeProviderModelsParams,
): Promise<ModelProbeResult[]> {
  return invoke<ModelProbeResult[]>("probe_provider_models", {
    appType: params.appType,
    providerId: params.providerId,
    models: params.models,
    concurrency: params.concurrency,
    timeoutSecs: params.timeoutSecs,
  });
}
