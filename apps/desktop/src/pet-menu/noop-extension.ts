import type { CreatePetMenuExtensionFn, PetMenuExtension } from "./extension-contract";

export type {
  CreatePetMenuExtensionFn,
  PetMenuExtension,
  PetMenuExtensionHost,
  PetMenuRadialNode,
} from "./extension-contract";

export const createPetMenuExtension: CreatePetMenuExtensionFn = (): PetMenuExtension => ({
  enabled: false,
  async init() {},
  async refresh() {},
  hasGameTab() {
    return false;
  },
  getGameTabBadge() {
    return "";
  },
  getHeaderBadge() {
    return null;
  },
  renderGamePanel() {},
  updateGamePanel() {
    return false;
  },
  onMenuClosed() {},
  buildExtraRadialNodes() {
    return [];
  },
  getRadialStateKey() {
    return [];
  },
  onBasePaletteSelected() {},
  getEquippedPaletteOverride() {
    return null;
  },
  destroy() {},
});
