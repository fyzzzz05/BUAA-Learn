import type {AppInfo} from '@/app/types'

type CliInfo = Pick<AppInfo, 'cli_binary_path' | 'platform'>

export function resolveCliCommand(info: CliInfo): string {
  return info.cli_binary_path?.trim() || (info.platform === 'windows' ? 'buaa-learn-cli.exe' : 'buaa-learn-cli')
}

function formatExecutableCall(command: string, platform?: string): string {
  if (/^[a-zA-Z0-9_./:-]+$/.test(command)) return command
  if (platform === 'windows') {
    // PowerShell requires the call operator for quoted executable paths.
    return "& '" + command.replaceAll("'", "''") + "'"
  }
  return "'" + command.replaceAll("'", "'\\''") + "'"
}

export function buildMcpClientConfig(info: CliInfo): string {
  return JSON.stringify({
    mcpServers: {
      'buaa-learn': {command: resolveCliCommand(info), args: ['mcp']},
    },
  }, null, 2)
}

export function buildCliStatusCommand(info: CliInfo): string {
  return formatExecutableCall(resolveCliCommand(info), info.platform) + ' status --json'
}

export function buildAiSetupPrompt(info: CliInfo): string {
  const command = resolveCliCommand(info)
  const mcpConfig = buildMcpClientConfig(info)
  const statusCommand = buildCliStatusCommand(info)
  return [
    '请帮我把本机的 BUAA Learn 接入为 MCP 服务（名称 `buaa-learn`，stdio 传输），用于查询我的北航课表、课堂速览、字幕、课件与作业线索：',
    '',
    `- 可执行文件：\`${command}\``,
    '- 启动参数：`["mcp"]`',
    '- 请根据你当前所处的客户端（如 Claude Code、Codex、Cursor、Claude Desktop 等）自动写入对应 MCP 配置，保留我已有的其他服务：',
    '',
    '```json',
    mcpConfig,
    '```',
    '',
    `配置完成后，请运行 \`${statusCommand}\` 验证本地数据可读，并告诉我是否需要重启或刷新 MCP 列表。`,
  ].join('\n')
}
