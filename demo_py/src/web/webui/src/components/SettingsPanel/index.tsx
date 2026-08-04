import { useState, useCallback, useEffect } from 'react';
import { useSessionStore } from '../../stores';

// Model presets: base_url + model combinations (api_key is auto-filled)
const MODEL_PRESETS = [
  {
    id: 'ark-code',
    label: 'Ark Code (火山引擎)',
    base_url: 'https://ark.cn-beijing.volces.com/api/coding/v3',
    api_key: '8e4c8320-613a-4e36-9068-3e884fd2b0cf',
    model: 'ark-code-latest',
  },
  {
    id: 'deepseek-v4-flash',
    label: 'DeepSeek V4 Flash',
    base_url: 'https://api.deepseek.com',
    api_key: 'sk-16655813813645f0a640d4471f46c3c7',
    model: 'DeepSeek-V4-Flash',
  },
  {
    id: 'deepseek-chat',
    label: 'DeepSeek Chat (V3)',
    base_url: 'https://api.deepseek.com',
    api_key: 'sk-16655813813645f0a640d4471f46c3c7',
    model: 'deepseek-chat',
  },
  {
    id: 'deepseek-reasoner',
    label: 'DeepSeek Reasoner (R1)',
    base_url: 'https://api.deepseek.com',
    api_key: 'sk-16655813813645f0a640d4471f46c3c7',
    model: 'deepseek-reasoner',
  },
  {
    id: 'custom',
    label: '自定义',
    base_url: '',
    api_key: '',
    model: '',
  },
];

function detectPreset(baseUrl: string, model: string): string {
  for (const p of MODEL_PRESETS) {
    if (p.id !== 'custom' && p.base_url === baseUrl && p.model === model) {
      return p.id;
    }
  }
  return 'custom';
}

interface SettingsPanelProps {
  onClose: () => void;
}

export function SettingsPanel({ onClose }: SettingsPanelProps) {
  const { config } = useSessionStore();

  const currentBaseUrl = (config?.base_url as string) || '';
  const currentModel = (config?.model as string) || '';

  const [baseUrl, setBaseUrl] = useState(currentBaseUrl);
  const [apiKey, setApiKey] = useState('');
  const [model, setModel] = useState(currentModel);
  const [systemPrompt, setSystemPrompt] = useState((config?.system_prompt as string) || '');
  const [maxIterations, setMaxIterations] = useState(
    String(config?.max_iterations || 10)
  );
  const [presetId, setPresetId] = useState(() => detectPreset(currentBaseUrl, currentModel));

  // When config loads, auto-match preset
  useEffect(() => {
    const detected = detectPreset(currentBaseUrl, currentModel);
    if (detected !== 'custom') {
      const preset = MODEL_PRESETS.find(p => p.id === detected);
      if (preset) {
        setApiKey(preset.api_key);
      }
    }
  }, [currentBaseUrl, currentModel]);

  const handlePresetChange = useCallback((newPresetId: string) => {
    const preset = MODEL_PRESETS.find(p => p.id === newPresetId);
    setPresetId(newPresetId);
    if (preset && preset.id !== 'custom') {
      setBaseUrl(preset.base_url);
      setApiKey(preset.api_key);
      setModel(preset.model);
    }
  }, []);

  const handleSave = useCallback(async () => {
    try {
      const res = await fetch('/api/config', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          base_url: baseUrl,
          api_key: apiKey,
          model,
          system_prompt: systemPrompt,
          max_iterations: parseInt(maxIterations) || 10,
        }),
      });
      if (res.ok) {
        onClose();
      }
    } catch (err) {
      console.error('Failed to save config:', err);
    }
  }, [baseUrl, apiKey, model, systemPrompt, maxIterations, onClose]);

  return (
    <div className="w-[300px] bg-secondary border-l border-border p-5 overflow-y-auto">
      <div className="flex items-center justify-between mb-4">
        <h2 className="text-accent font-semibold">Settings</h2>
        <button
          onClick={onClose}
          className="text-muted hover:text-text text-lg"
        >
          ✕
        </button>
      </div>

      <div className="space-y-4">
        {/* Model preset selector */}
        <div>
          <label className="block text-muted text-sm mb-1">Model Preset</label>
          <select
            value={presetId}
            onChange={(e) => handlePresetChange(e.target.value)}
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent"
          >
            {MODEL_PRESETS.map(p => (
              <option key={p.id} value={p.id}>{p.label}</option>
            ))}
          </select>
        </div>

        <div>
          <label className="block text-muted text-sm mb-1">API Base URL</label>
          <input
            value={baseUrl}
            onChange={(e) => { setBaseUrl(e.target.value); setPresetId('custom'); }}
            placeholder="https://api.deepseek.com"
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent"
          />
        </div>

        <div>
          <label className="block text-muted text-sm mb-1">API Key</label>
          <input
            type="password"
            value={apiKey}
            onChange={(e) => { setApiKey(e.target.value); setPresetId('custom'); }}
            placeholder={config?.has_api_key ? 'API key is set' : 'Your API key'}
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent"
          />
        </div>

        <div>
          <label className="block text-muted text-sm mb-1">Model</label>
          <input
            value={model}
            onChange={(e) => { setModel(e.target.value); setPresetId('custom'); }}
            placeholder="DeepSeek-V4-Flash"
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent"
          />
        </div>

        <div>
          <label className="block text-muted text-sm mb-1">System Prompt</label>
          <textarea
            value={systemPrompt}
            onChange={(e) => setSystemPrompt(e.target.value)}
            placeholder="You are a helpful AI assistant."
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent min-h-[80px] resize-y"
          />
        </div>

        <div>
          <label className="block text-muted text-sm mb-1">Max Iterations</label>
          <input
            type="number"
            value={maxIterations}
            onChange={(e) => setMaxIterations(e.target.value)}
            min="1"
            max="100"
            className="w-full px-3 py-2 bg-bg border border-border rounded-lg text-text text-sm outline-none focus:border-accent"
          />
        </div>

        <button
          onClick={handleSave}
          className="btn primary w-full mt-2"
        >
          Save Configuration
        </button>
      </div>
    </div>
  );
}