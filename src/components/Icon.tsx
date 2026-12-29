const icons = {
  send: 'M21 3 3 10l8 3 3 8 7-18ZM11 13 21 3',
  plus: 'M5 12h14M12 5v14',
  refresh: 'M20 11a8 8 0 0 0-14-4L4 9m0-5v5h5M4 13a8 8 0 0 0 14 4l2-2m0 5v-5h-5',
  trash: 'M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
  switch: 'M3 8h17l-4-4M21 16H4l4 4',
  check: 'm5 12 4 4L19 6',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0Zm-2 5 6 6',
  tune: 'M3 7h3m4 0h11M3 17h11m4 0h3M10 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0Zm8 10a2 2 0 1 1-4 0 2 2 0 1 1 4 0Z',
  globe: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM3 12h18M12 3c5 5 5 13 0 18-5-5-5-13 0-18Z',
  desktop: 'M5 4h14q2 0 2 2v8q0 2-2 2H5q-2 0-2-2V6q0-2 2-2Zm7 12v4m-4 0h8',
  down: 'm6 9 6 6 6-6',
  right: 'm9 6 6 6-6 6',
  close: 'M6 6l12 12M18 6 6 18',
  user: 'M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0Zm-12 12c0-7 16-7 16 0',
  box: 'M4 6c0-4 16-4 16 0v12c0 4-16 4-16 0ZM4 6c0 4 16 4 16 0M4 12c0 4 16 4 16 0',
  export: 'M12 15V3m-5 5 5-5 5 5M4 14v4q0 2 2 2h12q2 0 2-2v-4',
  import: 'M12 3v12m-5-5 5 5 5-5M4 14v4q0 2 2 2h12q2 0 2-2v-4',
  folder: 'M3 6q0-2 2-2h5l3 3h6q2 0 2 2v9q0 2-2 2H5q-2 0-2-2Z',
  settings: 'm9 5 1-3h4l1 3 2 1 3-.5 2 3.5-2 2v2l2 2-2 3.5-3-.5-2 1-1 3h-4l-1-3-2-1-3 .5L2 15l2-2v-2L2 9l2-3.5L7 6Zm6 7a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  alert: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 8v5m0 3v.2',
  clock: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 7v5l3 2',
  menu: 'M5 12h.25m6.6 0h.3m6.6 0H19',
};
export function Icon({ name, size = 16, spin = false }: { name: keyof typeof icons; size?: number; spin?: boolean }) {
  return <svg aria-hidden="true" className={spin ? 'shrink-0 animate-spin' : 'shrink-0'} width={size} height={size} fill="none" viewBox="0 0 24 24" stroke="currentColor" strokeWidth={name === 'menu' ? 3.3 : 1.8} strokeLinecap="round" strokeLinejoin="round"><path d={icons[name]} /></svg>;
}
