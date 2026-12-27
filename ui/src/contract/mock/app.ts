// The commands about this PC and this app.
import type { CommandName } from '../backend';
import type { McpClient, McpServer, PcAudioStatus } from '../bindings';
import { type Handlers, type MockHousehold, fail, notFound } from './state';

type Names = Extract<
  CommandName,
  | 'get_settings'
  | 'change_setting'
  | 'list_audio_outputs'
  | 'get_pc_audio'
  | 'set_pc_audio_route'
  | 'send_pc_sound'
  | 'stop_pc_sound'
  | 'list_mcp_clients'
  | 'preview_mcp_client_change'
  | 'apply_mcp_client_change'
  | 'show_window'
  | 'hide_window'
  | 'quit_app'
  | 'get_app_info'
  | 'get_diagnostics'
  | 'open_external_page'
  | 'repair_saved_data'
  | 'get_update_status'
>;

export function appCommands(h: MockHousehold): Handlers<Names> {
  let pcAudio: PcAudioStatus = { route: null, state: { kind: 'off' } };
  const client = (id: McpClient['id'], name: string, more: Partial<McpClient> = {}): McpClient => ({
    id,
    name,
    installed: true,
    connected: false,
    sonosConnected: false,
    sonosByFile: true,
    ...more,
  });
  let clients = [
    client('claudeCode', 'Claude Code'),
    client('claudeDesktop', 'Claude Desktop', { connected: true, sonosByFile: false }),
    client('cursor', 'Cursor', { installed: false }),
    client('vsCode', 'VS Code'),
  ];
  const fingerprint = (id: string, server: McpServer, connect: boolean) =>
    `${id}-${server}-${String(connect)}`;

  const setPcAudio = (status: PcAudioStatus) => {
    pcAudio = status;
    h.emit('pc-audio-changed', status);
    return status;
  };

  return {
    get_settings: () => structuredClone(h.settings),
    change_setting: ({ change }) => {
      h.settings = { ...h.settings, [change.setting]: change.value };
      h.emit('settings-changed', structuredClone(h.settings));
      return structuredClone(h.settings);
    },

    list_audio_outputs: () => [
      { id: 'speakers', name: 'Speakers', isDefault: true, active: true },
      { id: 'digital', name: 'Digital Output', isDefault: false, active: true },
    ],
    get_pc_audio: () => pcAudio,
    set_pc_audio_route: ({ route }) => {
      h.settings = { ...h.settings, pcAudioRoute: route };
      return setPcAudio({ route, state: { kind: route ? 'waiting' : 'off' } });
    },
    send_pc_sound: ({ room, onlyThisRoom }) => {
      if (onlyThisRoom) h.leave(room);
      h.playStream(room, { kind: 'pcAudio' }, 'This PC');
      h.changed();
      return setPcAudio({ ...pcAudio, state: { kind: 'streaming', room } });
    },
    stop_pc_sound: () => setPcAudio({ ...pcAudio, state: { kind: pcAudio.route ? 'waiting' : 'off' } }),

    list_mcp_clients: () => [...clients],
    preview_mcp_client_change: ({ client, server, connect }) => {
      const text =
        server === 'sonos'
          ? '"sonos": { "type": "http", "url": "https://mcp.ws.sonos.com/mcp" }'
          : '"wtfsonos": { "command": "wtfsonos.exe", "args": ["mcp"] }';
      const entries = [{ place: 'mcpServers', added: connect, text }];
      return {
        client,
        server,
        connect,
        files: [{ path: `C:\\Users\\you\\${client}.json`, newFile: false, entries }],
        fingerprint: fingerprint(client, server, connect),
      };
    },
    apply_mcp_client_change: ({ client, server, connect, fingerprint: seen }) => {
      if (seen !== fingerprint(client, server, connect)) {
        fail('listChanged', 'The file changed since the preview.', 'Look at the preview again.');
      }
      const change = server === 'sonos' ? { sonosConnected: connect } : { connected: connect };
      clients = clients.map((entry) => (entry.id === client ? { ...entry, ...change } : entry));
      return clients.find((entry) => entry.id === client) ?? notFound();
    },

    show_window: () => null,
    hide_window: () => null,
    quit_app: () => null,

    get_app_info: () => ({ version: '0.1.0', dataFolder: 'C:\\Users\\you\\AppData\\Roaming\\WTFSONOS' }),
    get_diagnostics: () => ({
      checks: [
        { name: 'Speakers found', passed: true, detail: '6 rooms' },
        { name: 'UPnP', passed: true, detail: 'On' },
      ],
      report: 'WTFSONOS 0.1.0\nRooms: 6\nUPnP: on',
      log: ['WARN the hotkey Next: The speaker did not answer.'],
      repairable: false,
    }),
    repair_saved_data: () => null,
    open_external_page: () => null,
    get_update_status: () => ({ state: { kind: 'current' }, problem: null }),
  };
}
