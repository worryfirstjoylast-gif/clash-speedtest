const SERVICE_URL_PREFIX =
  'https://github.com/clash-verge-rev/clash-verge-service-ipc/releases/download'

function findDependencyVersion(manifest, dependencyName) {
  const dependency = manifest
    .split(/\r?\n/)
    .find((line) => line.trimStart().startsWith(`${dependencyName} =`))
  return dependency?.match(/\bversion\s*=\s*"([^"]+)"/)?.[1]
}

export function resolveServiceRelease(
  cargoManifest,
  host,
  platform,
  workspaceManifest = '',
) {
  const dependencyName = 'clash_verge_service_ipc'
  const packageVersion =
    findDependencyVersion(cargoManifest, dependencyName) ||
    findDependencyVersion(workspaceManifest, dependencyName)
  if (!packageVersion) {
    throw new Error(
      `${dependencyName} dependency must declare a version inline or in [workspace.dependencies]`,
    )
  }

  const version = `v${packageVersion}`
  const archiveExt = platform === 'win32' ? 'zip' : 'tar.gz'
  const archiveFile = `clash-verge-service-ipc-${version}-${host}.${archiveExt}`
  return {
    version,
    archiveFile,
    downloadURL: `${SERVICE_URL_PREFIX}/${version}/${archiveFile}`,
  }
}
