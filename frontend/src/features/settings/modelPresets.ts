export type ModelPresetId =
  | 'zhipu'
  | 'siliconflow'
  | 'deepseek'
  | 'dashscope'
  | 'moonshot'
  | 'openai'
  | 'ollama'
  | 'custom'

export interface ModelPreset {
  id: ModelPresetId
  label: string
  baseUrl: string
  defaultModel: string
  recommendedModels: string[]
  keyUrl?: string
  keyLinkLabel?: string
  requiresApiKey?: boolean
  isCustom?: boolean
  expandBaseUrlByDefault?: boolean
  aliases?: string[]
}

export const MODEL_PRESETS: ModelPreset[] = [
  {
    id: 'zhipu',
    label: '智谱 BigModel',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    defaultModel: 'glm-4.7-flash',
    recommendedModels: ['glm-4.7-flash', 'glm-4.5-air', 'glm-4-plus'],
    keyUrl: 'https://open.bigmodel.cn/usercenter/apikeys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'siliconflow',
    label: '硅基流动 SiliconFlow',
    baseUrl: 'https://api.siliconflow.cn/v1',
    defaultModel: 'Qwen/Qwen2.5-7B-Instruct',
    recommendedModels: ['Qwen/Qwen2.5-7B-Instruct', 'Qwen/Qwen3-8B', 'deepseek-ai/DeepSeek-V3'],
    keyUrl: 'https://cloud.siliconflow.cn/account/ak',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'deepseek',
    label: 'DeepSeek',
    baseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-chat',
    recommendedModels: ['deepseek-chat', 'deepseek-reasoner'],
    keyUrl: 'https://platform.deepseek.com/api_keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'dashscope',
    label: '阿里云百炼',
    baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    defaultModel: 'qwen-plus',
    recommendedModels: ['qwen-plus', 'qwen-turbo', 'qwen-max'],
    keyUrl: 'https://bailian.console.aliyun.com/',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'moonshot',
    label: '月之暗面 Kimi',
    baseUrl: 'https://api.moonshot.cn/v1',
    defaultModel: 'kimi-k2-turbo-preview',
    recommendedModels: ['kimi-k2-turbo-preview', 'moonshot-v1-8k'],
    keyUrl: 'https://platform.moonshot.cn/console/api-keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'openai',
    label: 'OpenAI',
    baseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-4o-mini',
    recommendedModels: ['gpt-4o-mini', 'gpt-4.1-mini', 'gpt-4o'],
    keyUrl: 'https://platform.openai.com/api-keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'ollama',
    label: 'Ollama（本地）',
    baseUrl: 'http://127.0.0.1:11434/v1',
    defaultModel: 'qwen2.5:7b',
    recommendedModels: ['qwen2.5:7b', 'llama3.1:8b'],
    requiresApiKey: false,
    keyUrl: 'https://ollama.com/download',
    keyLinkLabel: '下载 Ollama',
    expandBaseUrlByDefault: true,
    aliases: ['http://localhost:11434/v1'],
  },
  {
    id: 'custom',
    label: '自定义（OpenAI 兼容）',
    baseUrl: '',
    defaultModel: '',
    recommendedModels: [],
    isCustom: true,
    expandBaseUrlByDefault: true,
  },
]

const OPENAI_DEFAULT_URL = 'https://api.openai.com/v1'

export function normalizeBaseUrl(url: string): string {
  return url.trim().replace(/\/+$/, '')
}

export function getModelPreset(id: ModelPresetId): ModelPreset {
  return MODEL_PRESETS.find(item => item.id === id) ?? MODEL_PRESETS[MODEL_PRESETS.length - 1]!
}

export function detectPresetByUrl(url: string): ModelPresetId {
  const normalized = normalizeBaseUrl(url).toLowerCase()
  if (!normalized) return 'custom'
  for (const preset of MODEL_PRESETS) {
    if (!preset.baseUrl) continue
    if (normalizeBaseUrl(preset.baseUrl).toLowerCase() === normalized) {
      return preset.id
    }
    if (preset.aliases?.some(alias => normalizeBaseUrl(alias).toLowerCase() === normalized)) {
      return preset.id
    }
  }
  return 'custom'
}

export function detectInitialPreset(
  model?: {
    ready?: boolean
    base_url?: string
    model?: string
    has_key?: boolean
  } | null,
): {presetId: ModelPresetId; baseUrl: string; model: string} {
  const savedUrl = normalizeBaseUrl(model?.base_url ?? '')
  const savedModel = (model?.model ?? '').trim()
  const isUnconfiguredDefault =
    !model?.ready &&
    !savedModel &&
    !model?.has_key &&
    (!savedUrl || savedUrl.toLowerCase() === OPENAI_DEFAULT_URL)

  if (isUnconfiguredDefault) {
    const zhipu = getModelPreset('zhipu')
    return {
      presetId: zhipu.id,
      baseUrl: zhipu.baseUrl,
      model: zhipu.defaultModel,
    }
  }

  return {
    presetId: detectPresetByUrl(savedUrl),
    baseUrl: savedUrl,
    model: savedModel,
  }
}

export function isLoopbackUrl(url: string): boolean {
  try {
    const parsed = new URL(normalizeBaseUrl(url))
    const host = parsed.hostname.toLowerCase()
    return host === 'localhost' || host === '127.0.0.1' || host === '::1' || host === '[::1]'
  } catch {
    return false
  }
}

export function buildModelFingerprint(
  baseUrl: string,
  model: string,
  apiKey: string,
  reusingSavedKey: boolean,
): string {
  return JSON.stringify([
    normalizeBaseUrl(baseUrl),
    model.trim(),
    apiKey.trim(),
    Boolean(reusingSavedKey),
  ])
}

export function mergeModelOptions(
  fetched: string[],
  recommended: string[],
  current: string,
): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const raw of [current, ...recommended, ...fetched]) {
    const val = raw.trim()
    if (!val || seen.has(val)) continue
    seen.add(val)
    out.push(val)
  }
  return out
}
