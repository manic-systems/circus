{
  craneLib,
  commonArgs,
  cargoArtifacts,
  cacert,
  lib,
  stdenv,
  makeWrapper,
  bubblewrap,
}:
craneLib.buildPackage (commonArgs
  // {
    inherit cargoArtifacts;
    pname = "circus-queue-runner";
    cargoExtraArgs = "--package circus-queue-runner";
    useNextest = true;
    nativeBuildInputs = commonArgs.nativeBuildInputs or [] ++ [cacert] ++ lib.optionals stdenv.hostPlatform.isLinux [makeWrapper];
    env = commonArgs.env or {} // {SSL_CERT_FILE = "${cacert}/etc/ssl/certs/ca-bundle.crt";};
    postFixup = lib.optionalString stdenv.hostPlatform.isLinux ''
      wrapProgram $out/bin/circus-queue-runner \
        --prefix PATH : ${lib.makeBinPath [bubblewrap]}
    '';
  })
