import { invoke } from '@tauri-apps/api/core';
import type {
  AgentConfig,
  CliIntegrationStatus,
  DoctorReport,
  ExportConfigOptions,
  ImportPreview,
  PaperInfo,
  PrinterInfo,
  TaskHistoryEvent,
  TaskHistoryJob,
  TaskLogEntry,
} from '@/types';

/** Reads the persisted agent configuration through Tauri. */
export function getConfig(): Promise<AgentConfig> {
  return invoke<AgentConfig>('get_config');
}

/** Runs the desktop read-only environment checks shared with the CLI. */
export function runDoctor(): Promise<DoctorReport> {
  return invoke<DoctorReport>('run_doctor');
}

/** Saves the agent configuration through Tauri. */
export function saveConfig(config: AgentConfig): Promise<AgentConfig> {
  return invoke<AgentConfig>('save_config', { config });
}

/** Exports an encrypted configuration file. */
export function exportConfigFile(
  path: string,
  password: string,
  options: ExportConfigOptions,
): Promise<void> {
  return invoke<void>('export_config_file', { path, password, options });
}

/** Previews the changes an encrypted configuration file would import. */
export function previewConfigImport(path: string, password: string): Promise<ImportPreview> {
  return invoke<ImportPreview>('preview_config_import', { path, password });
}

/** Imports an encrypted configuration file and returns the saved agent configuration. */
export function importConfigFile(
  path: string,
  password: string,
  expectedFileHash: string,
): Promise<AgentConfig> {
  return invoke<AgentConfig>('import_config_file', { path, password, expectedFileHash });
}

/** Runs a connection test with the current remote task configuration. */
export function testRemoteConnection(config: AgentConfig): Promise<void> {
  return invoke<void>('test_remote_connection', { config });
}

/** Reads whether the running desktop app is a debug build. */
export function isDebugBuild(): Promise<boolean> {
  return invoke<boolean>('is_debug_build');
}

export function getCliIntegrationStatus(): Promise<CliIntegrationStatus> {
  return invoke<CliIntegrationStatus>('get_cli_integration_status');
}

export function installCliIntegration(): Promise<CliIntegrationStatus> {
  return invoke<CliIntegrationStatus>('install_cli_integration');
}

export function uninstallCliIntegration(): Promise<CliIntegrationStatus> {
  return invoke<CliIntegrationStatus>('uninstall_cli_integration');
}

/** Reads the recent task logs kept by the local agent. */
export function getLogs(): Promise<TaskLogEntry[]> {
  return invoke<TaskLogEntry[]>('get_logs');
}

/** Reads the recent task history. */
export function getTaskHistory(): Promise<TaskHistoryJob[]> {
  return invoke<TaskHistoryJob[]>('get_task_history');
}

/** Reads the history events of a task. */
export function getTaskHistoryEvents(jobId: string): Promise<TaskHistoryEvent[]> {
  return invoke<TaskHistoryEvent[]>('get_task_history_events', { jobId });
}

/** Clears the local task history. */
export function clearTaskHistory(): Promise<void> {
  return invoke<void>('clear_task_history');
}

/** Reads the printer list through the shared command service. */
export function fetchPrinters(): Promise<PrinterInfo[]> {
  return invoke<PrinterInfo[]>('list_printers');
}

/** Reads the paper sizes of a printer through the shared command service. */
export function fetchPapers(printerName: string): Promise<PaperInfo[]> {
  return invoke<PaperInfo[]>('list_papers', { printerName });
}

/** Submits a calibration test page with the current default print settings. */
export function printTestPage(config: AgentConfig): Promise<void> {
  return invoke<void>('print_test', { config });
}
