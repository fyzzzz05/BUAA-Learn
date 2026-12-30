export type ModelPresetId =
  | 'zhipu'
  | 'deepseek'
  | 'siliconflow'
  | 'dashscope'
  | 'moonshot'
  | 'openrouter'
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
    defaultModel: 'glm-5.3-flash',
    recommendedModels: ['glm-5.3-flash', 'glm-5.4', 'glm-5-turbo', 'glm-4.7-flash'],
    keyUrl: 'https://open.bigmodel.cn/usercenter/apikeys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'deepseek',
    label: 'DeepSeek',
    baseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-flash',
    recommendedModels: ['deepseek-flash', 'deepseek-v4-pro'],
    keyUrl: 'https://platform.deepseek.com/api_keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'siliconflow',
    label: '硅基流动 SiliconFlow',
    baseUrl: 'https://api.siliconflow.cn/v1',
    defaultModel: 'deepseek-ai/DeepSeek-V4.1-Flash',
    recommendedModels: [
      'deepseek-ai/DeepSeek-V4.1-Flash',
      'zai-org/GLM-5.3',
      'Qwen/Qwen3.5-9B',
    ],
    keyUrl: 'https://cloud.siliconflow.cn/account/ak',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'dashscope',
    label: '阿里云百炼',
    baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    defaultModel: 'qwen3.8-flash',
    recommendedModels: ['qwen3.8-flash', 'qwen3.7-plus', 'qwen3.8-max', 'qwen4-max'],
    keyUrl: 'https://bailian.console.aliyun.com/',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'moonshot',
    label: '月之暗面 Kimi',
    baseUrl: 'https://api.moonshot.cn/v1',
    defaultModel: 'kimi-k3.2-flash',
    recommendedModels: ['kimi-k3.2-flash', 'kimi-k3.1-pro', 'kimi-k3.1-pro-highspeed'],
    keyUrl: 'https://platform.moonshot.cn/console/api-keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'openrouter',
    label: 'OpenRouter',
    baseUrl: 'https://openrouter.ai/api/v1',
    defaultModel: 'deepseek/deepseek-v4.1-flash',
    recommendedModels: [
      'deepseek/deepseek-v4.1-flash',
      'openai/gpt-6.3-astra',
      'anthropic/claude-sonnet-5.6',
      'google/gemini-helium',
    ],
    keyUrl: 'https://openrouter.ai/keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'openai',
    label: 'OpenAI',
    baseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-6-luna',
    recommendedModels: ['gpt-6-luna', 'gpt-6.2-sol', 'gpt-6.3-astra'],
    keyUrl: 'https://platform.openai.com/api-keys',
    keyLinkLabel: '获取 API Key',
  },
  {
    id: 'ollama',
    label: 'Ollama（本地）',
    baseUrl: 'http://127.0.0.1:11434/v1',
    defaultModel: 'qwen3.8:8b',
    recommendedModels: ['qwen3.8:8b', 'qwen4:35b-a3b'],
    requiresApiKey: false,
    keyUrl: 'https://ollama.com/download',
    keyLinkLabel: '下载 Ollama',
    expandBaseUrlByDefault: true,
    aliases: ['http://localhost:11434/v1'],
  },
  {
    id: 'custom',
    label: '自定义服务商',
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

/**
 * When the provider returned a live model list, trust it exclusively so retired
 * preset IDs never pollute the list, while still bubbling live recommended IDs
 * to the top. Fall back to preset recommendations only when no live list exists.
 */
export function resolveDisplayedModels(
  fetched: string[],
  recommended: string[],
): string[] {
  const cleanFetched: string[] = []
  const fetchedSeen = new Set<string>()
  for (const raw of fetched) {
    const id = raw.trim()
    if (!id || fetchedSeen.has(id)) continue
    fetchedSeen.add(id)
    cleanFetched.push(id)
  }

  if (cleanFetched.length > 0) {
    const recRank = new Map<string, number>()
    recommended.forEach((raw, idx) => {
      const id = raw.trim()
      if (id && !recRank.has(id)) recRank.set(id, idx)
    })
    return [...cleanFetched].sort((a, b) => {
      const ra = recRank.get(a)
      const rb = recRank.get(b)
      if (ra !== undefined && rb !== undefined) return ra - rb
      if (ra !== undefined) return -1
      if (rb !== undefined) return 1
      return 0
    })
  }

  const fallback: string[] = []
  const fallbackSeen = new Set<string>()
  for (const raw of recommended) {
    const id = raw.trim()
    if (!id || fallbackSeen.has(id)) continue
    fallbackSeen.add(id)
    fallback.push(id)
  }
  return fallback
}
