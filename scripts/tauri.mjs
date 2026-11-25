// Runs the Tauri CLI with NO_STRIP=true on every platform. linuxdeploy's
// bundled strip cannot read newer ELF sections and fails AppImage builds;
// the inline `NO_STRIP=true tauri` form only works in POSIX shells, so it
// broke the Windows release build. A value already in the environment wins.
// After a successful `build`, the installers are copied to Nextcloud.
import { spawnSync } from "node:child_process";
import { constants, copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const result = spawnSync("tauri", process.argv.slice(2), {
  stdio: "inherit",
  env: { NO_STRIP: "true", ...process.env },
  shell: process.platform === "win32",
});
if (result.error) {
  console.error(result.error);
  process.exit(1);
}
if (result.status === 0 && process.argv[2] === "build") {
  collectInstallers(join("src-tauri", "target", "release", "bundle"));
}
process.exit(result.status ?? 1);

// Copies this version's NSIS setup and MSI to Nextcloud\Projects\Installers\simple-mail.
// A file of the same name already there is left untouched.
function collectInstallers(bundleDir, home = homedir(), platform = process.platform) {
  const projects = join(home, "Nextcloud", "Projects");
  if (platform !== "win32" || !existsSync(projects)) {
    console.log("Installers not copied: not Windows, or Nextcloud\\Projects is absent.");
    return;
  }
  const { version } = JSON.parse(readFileSync("package.json", "utf8"));
  const target = join(projects, "Installers", "simple-mail");
  mkdirSync(target, { recursive: true });
  for (const file of [
    join("nsis", `simple-mail_${version}_x64-setup.exe`),
    join("msi", `simple-mail_${version}_x64_en-US.msi`),
  ]) {
    const name = file.split(/[\\/]/).pop();
    try {
      copyFileSync(join(bundleDir, file), join(target, name), constants.COPYFILE_EXCL);
      console.log(`Copied ${name} to ${target}`);
    } catch (e) {
      console.log(`Not copied ${name}: ${e.code}`);
    }
  }
}
