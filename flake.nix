{
  outputs = {nixpkgs, ...}: let
    inherit (nixpkgs.lib) genAttrs mapAttrs flip;
  in {
    packages = flip mapAttrs nixpkgs.legacyPackages (_: pkgs:
      genAttrs ["pnnsul" "relarc" "fstnns" "sleepier"] (
        name:
          pkgs.callPackage ({rustPlatform}:
            rustPlatform.buildRustPackage {
              inherit name;
              meta.mainProgram = name;
              src = ./${name}/.;
              env.RUSTFLAGS = "-Cprefer-dynamic=true";
              cargoLock.lockFile = ./${name}/Cargo.lock;
            }) {}
      ));
  };
}
