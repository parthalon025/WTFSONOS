// The commands about this PC and this app.
import type { CommandName } from '../backend';
import type { McpClient, PcAudioStatus } from '../bindings';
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
>;

export function appCommands(h: MockHousehold): Handlers<Names> {
  let pcAudio: PcAudioStatus = { route: null, state: { kind: 'off' } };
  let clients: McpClient[] = [
    { id: 'claudeCode', name: 'Claude Code', installed: true, connected: false },
    { id: 'claudeDesktop', name: 'Claude Desktop', installed: true, connected: true },
    { id: 'cursor', name: 'Cursor', installed: false, connected: false },
    { id: 'vsCode', name: 'Visual Studio Code', installed: true, connected: false },
  ];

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
    send_pc_sound: ({ room }) => {
      h.playStream(room, { kind: 'pcAudio' }, 'This PC');
      h.changed();
      return setPcAudio({ ...pcAudio, state: { kind: 'streaming', room } });
    },
    stop_pc_sound: () => setPcAudio({ ...pcAudio, state: { kind: pcAudio.route ? 'waiting' : 'off' } }),

    list_mcp_clients: () => [...clients],
    preview_mcp_client_change: ({ client, connect }) => {
      const without = '{\n  "mcpServers": {}\n}\n';
      const entry = '"wtfsonos": { "command": "wtfsonos.exe", "args": ["mcp"] }';
      const added = `{\n  "mcpServers": {\n    ${entry}\n  }\n}\n`;
      return {
        client,
        connect,
        files: [
          {
            path: `C:\\Users\\you\\${client}.json`,
            before: connect ? without : added,
            after: connect ? added : without,
          },
        ],
        fingerprint: `${client}-${String(connect)}`,
      };
    },
    apply_mcp_client_change: ({ client, connect, fingerprint }) => {
      if (fingerprint !== `${client}-${String(connect)}`) {
        fail('listChanged', 'The file changed since the preview.', 'Look at the preview again.');
      }
      clients = clients.map((entry) => (entry.id === client ? { ...entry, connected: connect } : entry));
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
    }),
    open_external_page: () => null,
  };
}
