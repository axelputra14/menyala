export interface AppEntry {
  /** Assigned by the backend when apps.json is loaded, or by the editor for new apps */
  id: string;
  name: string;
  exe: string;
  publisher: string;
  icon?: string | null;
}
