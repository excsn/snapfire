/** A filter in the open dialog: its label and the extensions it shows, without the dot. */
export interface FileFilter {
    name: string;
    extensions: string[];
}
export interface OpenFileOptions {
    multiple?: boolean;
    filters?: FileFilter[];
}
export interface OpenFolderOptions {
    title?: string;
    directory?: string;
}
export interface SaveFileOptions {
    name?: string;
    directory?: string;
    filters?: FileFilter[];
}
/** Whether the page is in an `fsr --desktop` window, where the calls below answer. Always false on the server. */
export declare function isDesktop(): boolean;
/** The system's open dialog: the chosen paths, `null` when the user cancels. */
export declare function openFile(options?: OpenFileOptions): Promise<string[] | null>;
/** Opens an `http`, `https` or `mailto` link in the system's browser or mail app. */
export declare function openExternal(url: string): Promise<void>;
/** The system's folder dialog: the chosen folder's absolute path, `null` when the user cancels. */
export declare function openFolder(options?: OpenFolderOptions): Promise<string | null>;
/** The system's save dialog: the absolute path the user chose, `null` when they cancel. Nothing is written. */
export declare function saveFile(options?: SaveFileOptions): Promise<string | null>;
/** Opens the system's file manager on the folder holding `path`, or on `path` when it is a folder. */
export declare function showInFolder(path: string): Promise<void>;
