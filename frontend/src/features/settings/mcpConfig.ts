import type {AppInfo} from '@/app/types'

type CliInfo = Pick<AppInfo, 'cli_binary_path' | 'platform'>

export function resolveCliCommand(info: CliInfo): string {
  return info.cli_binary_path?.trim() || (info.platform === 'windows' ? 'buaa-learn-cli.exe' : 'buaa-learn-cli')
}

export function buildMcpClientConfig(info: CliInfo): string {
  return JSON.stringify({
    mcpServers: {
      'buaa-learn': {command: resolveCliCommand(info), args: ['mcp']},
    },
  }, null, 2)
}

export function buildCliStatusCommand(info: CliInfo): string {
  const command = resolveCliCommand(info)
  if (/^[a-zA-Z0-9_./:-]+$/.test(command)) return command + ' status --json'
  if (info.platform === 'windows') {
    // PowerShell requires the call operator for quoted executable paths.
    return "& '" + command.replaceAll("'", "''") + "' status --json"
  }
  return "'" + command.replaceAll("'", "'\\''") + "' status --json"
}
