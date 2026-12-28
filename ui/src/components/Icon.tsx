// Line icons on a 24 by 24 grid. Always decorative: the control around one carries the name.
const PATHS = {
  play: 'M8 5.5v13l11-6.5z',
  pause: 'M8.5 5.5v13M15.5 5.5v13',
  stop: 'M7 7h10v10H7z',
  next: 'M6 6l9 6-9 6zM18 6v12',
  previous: 'M18 6l-9 6 9 6zM6 6v12',
  back: 'M11 7l-6 5 6 5M19 7l-6 5 6 5',
  forward: 'M13 7l6 5-6 5M5 7l6 5-6 5',
  volume: 'M4 9.5v5h3.5L13 19V5L7.500 9.5zM16.5 9a4 4 0 010 6M19 6.5a8 8 0 010 11',
  muted: 'M4 9.5v5h3.5L13 19V5L7.500 9.5zM17 9.5l5 5M22 9.5l-5 5',
  minus: 'M6 12h12',
  plus: 'M6 12h12M12 6v12',
  shuffle: 'M4 7h3c5 0 5 10 10 10h3M4 17h3c2 0 3-1.5 4-3M13 10c1-1.500 2-3 4-3h3M18 4l3 3-3 3M18 14l3 3-3 3',
  repeat:
    'M5 11V9.500A2.500 2.500 0 017.500 7H19M16 4l3 3-3 3M19 13v1.500a2.500 2.500 0 01-2.500 2.500H5M8 20l-3-3 3-3',
  repeatOne:
    'M5 11V9.500A2.500 2.500 0 017.500 7H19M16 4l3 3-3 3M19 13v1.500a2.500 2.500 0 01-2.500 2.500H5M8 20l-3-3 3-3M10.500 10.700l1.800-1.200v5',
  close: 'M6 6l12 12M18 6L6 18',
  up: 'M6 15l6-6 6 6',
  down: 'M6 9l6 6 6-6',
  left: 'M15 6l-6 6 6 6',
  more: 'M4.5 12h1M11.5 12h1M18.5 12h1',
  menu: 'M4 7h16M4 12h16M4 17h16',
  favorite:
    'M12 3.500l2.600 5.300 5.900.900-4.300 4.100 1 5.800-5.200-2.700-5.200 2.700 1-5.800-4.300-4.100 5.900-.900z',
  lock: 'M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 017 0v3',
  unlock: 'M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 016.800-1.200',
  trash: 'M5 7h14M9.500 7V4.500h5V7M7 7l1 13h8l1-13',
  rooms: 'M4 4h7v16H4zM15 4h5v7h-5zM15 15h5v5h-5zM7.500 14h.01',
  playing: 'M12 3a9 9 0 100 18 9 9 0 000-18zM10 8.500v7l6-3.500z',
  queue: 'M4 6h16M4 11h16M4 16h9M18 14v6M15 17h6',
  music: 'M9 18V5l11-2v13M9 18a3 2.500 0 11-6 0 3 2.500 0 016 0zM20 16a3 2.500 0 11-6 0 3 2.500 0 016 0z',
  sound: 'M6 4v9M6 17v3M12 4v3M12 11v9M18 4v11M18 19v1M4 15h4M10 9h4M16 17h4',
  alarm: 'M12 6a7.500 7.500 0 100 15 7.500 7.500 0 000-15zM12 9.500v4l2.500 2M4 6l3-3M20 6l-3-3',
  presets: 'M6 4h12v16l-6-4-6 4z',
  pc: 'M3 5h18v11H3zM9 20h6M12 16v4',
  settings:
    'M12 9a3 3 0 100 6 3 3 0 000-6zM12 3v2.500M12 18.500V21M3 12h2.500M18.500 12H21M5.600 5.600l1.800 1.800M16.600 16.600l1.800 1.800M18.400 5.600l-1.800 1.800M7.400 16.600l-1.800 1.800',
  expand: 'M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7',
  mini: 'M3 5h18v14H3zM12 12h7v5h-7z',
};

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      <path d={PATHS[name]} />
    </svg>
  );
}
