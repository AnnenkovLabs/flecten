import packageJson from "../../../package.json?raw";

/** The version this build was made from; release tags are `v` plus this. */
export const APP_VERSION = (JSON.parse(packageJson) as { version: string }).version;
