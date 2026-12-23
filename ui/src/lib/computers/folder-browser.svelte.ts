/** The folder browser of another computer is one dialog, asked for from several places. */
export const folderBrowser = $state<{ request: { computer?: string } | null }>({ request: null });

export function openFolders(computer?: string): void {
  folderBrowser.request = computer ? { computer } : {};
}
