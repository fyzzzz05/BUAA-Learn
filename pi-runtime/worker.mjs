import { createInterface } from 'node:readline';
import { Agent } from '@earendil-works/pi-agent-core';
import { createAssistantMessageEventStream } from '@earendil-works/pi-ai';

if (process.argv.includes('--check')) {
  console.log('BUAA_PI_WORKER_OK');
  process.exit(0);
}

const input = createInterface({ input: process.stdin, crlfDelay: Infinity })[Symbol.asyncIterator]();
const send = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);
async function receive() {
  const line = await input.next();
  if (line.done) throw new Error('Python bridge disconnected');
  return JSON.parse(line.value);
}
async function request(type, fields) {
  send({ type, ...fields });
  return receive();
}

const { prompt, instructions, tools: definitions } = await receive();
// Model traffic stays in the Python transport. This descriptor has no credentials.
const cost = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 };
const model = {
  id: 'course-model', name: 'Course model', api: 'openai-completions', provider: 'buaa',
  baseUrl: 'http://127.0.0.1', reasoning: false, input: ['text'], contextWindow: 8192, maxTokens: 2048, cost,
};
let submitted = false;
const tools = definitions.map(({ name, description, parameters }) => ({
  name, label: name, description, parameters,
  async execute(id, args) {
    const { result, accepted } = await request('tool', { name, id, args });
    if (accepted) submitted = true;
    return { content: [{ type: 'text', text: JSON.stringify(result) }], details: {}, terminate: Boolean(accepted) };
  },
}));
const agent = new Agent({
  initialState: { model, systemPrompt: instructions, tools },
  toolExecution: 'sequential',
  streamFn() {
    const stream = createAssistantMessageEventStream();
    void request('model', {}).then(({ content }) => {
      const stopReason = content.some((part) => part.type === 'toolCall') ? 'toolUse' : 'stop';
      const message = {
        role: 'assistant', api: model.api, provider: model.provider, model: model.id, content, stopReason,
        timestamp: Date.now(), usage: { ...cost, totalTokens: 0, cost: { ...cost, total: 0 } },
      };
      stream.push({ type: 'start', partial: message });
      stream.push({ type: 'done', reason: stopReason, message });
    }).catch(() => stream.end());
    return stream;
  },
  finishTurn({ message }) {
    if (submitted) return { action: 'end' };
    if (message.stopReason === 'stop') return { action: 'continue' };
  },
});
await agent.prompt(prompt);
send({ type: 'done' });
// Stop listening when the host closes stdin after receiving the final event.
