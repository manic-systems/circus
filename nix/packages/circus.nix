{
  craneLib,
  commonArgs,
  cargoArtifacts,
  cargoExtraArgs,
  lib,
  stdenv,
  runCommand,
  makeWrapper,
  bubblewrap,
}: let
  workspace = craneLib.buildPackage (commonArgs
    // {
      inherit cargoArtifacts cargoExtraArgs;
      pname = "circus";

      # The bundled browser assets are read from vendored sources, which only
      # exist at build time.
      postInstall = ''
        $out/bin/circus-server --bundle-assets $out/share/circus-server/assets
      '';
    });

  split = pname: bin: script:
    runCommand "${pname}-${workspace.version}" {
      inherit pname;
      inherit (workspace) version;
      nativeBuildInputs = [makeWrapper];
      meta.mainProgram = bin;
    } ''
      install -Dm755 ${workspace}/bin/${bin} $out/bin/${bin}
      ${script}
    '';
in {
  inherit workspace;
  circus-cli = split "circus-cli" "circusctl" "";
  circus-evaluator = split "circus-evaluator" "circus-evaluator" "";
  circus-remote-cache = split "circus-remote-cache" "circus-remote-cache" "";
  circus-server = split "circus-server" "circus-server" ''
    cp -r ${workspace}/share $out/share
  '';
  circus-queue-runner = split "circus-queue-runner" "circus-queue-runner" (lib.optionalString stdenv.hostPlatform.isLinux ''
    wrapProgram $out/bin/circus-queue-runner --prefix PATH : ${lib.makeBinPath [bubblewrap]}
  '');
}
