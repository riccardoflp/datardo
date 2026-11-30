/**
 * The text of the interface of the tab area, word for word as its cards write it (R10.1).
 */

/** The text of the tab area. */
export const text = {
  strip: {
    label: 'Tabs',
    allTabs: 'All tabs',
    close: (title: string) => `Close ${title}`,
    unsaved: 'unsaved changes',
    /** The number of the tabs of a collapsed group, in its chip. */
    count: (count: number) => `${String(count)} ${count === 1 ? 'tab' : 'tabs'}`,
    /** After the name of a read-only connection's group, in its chip. */
    readOnly: 'read-only',
    /** The state a group's dot says. */
    states: { filled: 'connected', ring: 'not connected', error: 'failed' },
  },
  kinds: {
    app: 'page tab',
    collection: 'collection tab',
    document: 'document tab',
    keys: 'keys tab',
    key: 'key tab',
    page: 'page tab',
    playground: 'playground tab',
    console: 'console tab',
  },
  titles: {
    keys: 'Keys',
    console: 'Console',
    playground: (number: number) => `Playground ${String(number)}`,
    newConnection: 'New connection',
    editConnection: (name: string) => `Edit ${name}`,
  },
  menu: {
    label: (title: string) => `Menu of ${title}`,
    close: 'Close',
    closeOthers: 'Close others',
    closeTabsOf: (connection: string) => `Close tabs of ${connection}`,
    closeAll: 'Close all',
    reopen: 'Reopen closed tab',
    pin: 'Pin',
    unpin: 'Unpin',
    copyPath: 'Copy path',
    openOnAnother: 'Open on another connection…',
    saveAs: 'Save as…',
    collapseGroup: 'Collapse group',
    expandGroup: 'Expand group',
  },
  plans: {
    open: 'Open tab',
    activate: 'Make tab active',
    close: 'Close tab',
    closeOthers: 'Close other tabs',
    closeTabsOf: (connection: string) => `Close tabs of ${connection}`,
    closeAll: 'Close all tabs',
    reopen: 'Reopen closed tab',
    move: 'Move tab',
    collapse: 'Collapse group',
    expand: 'Expand group',
    restore: 'Restore tabs',
  },
  steps: {
    open: (name: string) => `open the tab ${name}`,
    activate: (name: string) => `make the tab ${name} active`,
    rememberPlace: (name: string) => `remember ${name} as a recent place`,
    close: (name: string) => `close the tab ${name}`,
    save: (name: string) => `save the tab ${name}`,
    move: (name: string, place: number) => `move the tab ${name} to place ${String(place)}`,
    collapse: (connection: string) => `collapse the group of ${connection}`,
    expand: (connection: string) => `expand the group of ${connection}`,
    of: (name: string, connection: string) => `${name} of ${connection}`,
  },
  question: {
    title: (title: string) => `Do you want to save the changes you made to ${title}?`,
    line: "Your changes will be lost if you don't save them.",
    field: 'Changes',
    save: 'Save',
    button: 'Close',
  },
  refusals: {
    noConnection: 'That connection no longer exists.',
  },
  commands: {
    next: 'Next tab',
    previous: 'Previous tab',
    goTo: (number: number) => `Go to tab ${String(number)}`,
    last: 'Go to last tab',
    close: 'Close tab',
    closeOthers: 'Close other tabs',
    closeConnection: 'Close tabs of this connection',
    closeAll: 'Close all tabs',
    reopen: 'Reopen closed tab',
    moveLeft: 'Move tab left',
    moveRight: 'Move tab right',
    collapseGroup: 'Collapse group',
  },
};
