{ inputs, ... }:
{
  flake.overlays.default =
    final: _:
    let
      mkLineloft = import ../toolchain.nix { inherit inputs; };
    in
    {
      lineloft-editor = mkLineloft final;
    };
}
