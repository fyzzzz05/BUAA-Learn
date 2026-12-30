import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {transformSync} from 'esbuild'

const source = readFileSync(new URL('./mcpConfig.ts', import.meta.url), 'utf8')
const {code} = transformSync(source, {loader: 'ts', format: 'esm', target: 'es2022'})
const {
  resolveCliCommand,
  buildMcpClientConfig,
  buildCliStatusCommand,
  buildAiSetupPrompt,
} = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

for (const [platform, path, command, shell] of [
  ['macos', ' /Applications/BUAA Learn/cli ', '/Applications/BUAA Learn/cli', "'/Applications/BUAA Learn/cli'"],
  ['windows', "C:\\User's Apps\\cli.exe", "C:\\User's Apps\\cli.exe", "& 'C:\\User''s Apps\\cli.exe'"],
  ['linux', "/opt/a'b/cli", "/opt/a'b/cli", "'/opt/a'\\''b/cli'"],
  ['macos', null, 'buaa-learn-cli', 'buaa-learn-cli'],
  ['windows', '  ', 'buaa-learn-cli.exe', 'buaa-learn-cli.exe'],
]) {
  test(`${platform} CLI and MCP config for ${command}`, () => {
    const info = {platform, cli_binary_path: path}
    assert.equal(resolveCliCommand(info), command)
    assert.equal(buildCliStatusCommand(info), shell + ' status --json')
    const config = {mcpServers: {'buaa-learn': {command, args: ['mcp']}}}
    const json = buildMcpClientConfig(info)
    assert.deepEqual(JSON.parse(json), config)
    assert.equal(json, JSON.stringify(config, null, 2))
    const prompt = buildAiSetupPrompt(info)
    assert.ok(prompt.includes(command))
    assert.ok(prompt.includes(json))
    assert.ok(prompt.includes(shell + ' status --json'))
  })
}
