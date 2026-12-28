{
  description = "Hyper fast email client for the modern human, written in Rust";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forSystems (pkgs: rec {
        kbox = pkgs.callPackage ./nix/package.nix { };
        default = kbox;
      });
      overlays.default = final: _: { kbox = final.callPackage ./nix/package.nix { }; };
      formatter = forSystems (pkgs: pkgs.nixfmt-rfc-style);
    };
}
