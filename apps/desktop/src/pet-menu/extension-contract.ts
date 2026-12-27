import type { IconName } from "../shared/icons";
import type { AppSnapshot, PaletteId } from "../shared/types";

export interface PetMenuRadialNode {
  id: string;
  label: string;
  iconName: IconName;
  active?: boolean;
  onClick: () => void;
}

export interface PetMenuExtensionHost {
  getAppSnapshot(): AppSnapshot | null;
  requestRender(animateEntrance?: boolean, animateDrawer?: boolean): void;
  showBanner(text: string, isError?: boolean): void;
  syncTheme(): void;
  openGameMode(): void;
  setPanelLayout?(opts: { expanded: boolean; pinned: boolean }): void;
  isPanelExpanded?(): boolean;
}

export interface PetMenuExtension {
  readonly enabled: boolean;
  init(host: PetMenuExtensionHost): Promise<void>;
  refresh(): Promise<void>;
  hasGameTab(): boolean;
  getGameTabBadge(): string;
  getHeaderBadge(): string | null;
  renderGamePanel(container: HTMLElement): void;
  updateGamePanel?(container: HTMLElement): boolean;
  onMenuClosed?(): void;
  buildExtraRadialNodes(): PetMenuRadialNode[];
  filterBaseRadialNodes?(baseNodes: PetMenuRadialNode[]): PetMenuRadialNode[];
  getRadialStateKey(): unknown[];
  onBasePaletteSelected(palette: PaletteId): void;
  getEquippedPaletteOverride(): string | null;
  destroy(): void;
}

export type CreatePetMenuExtensionFn = () => PetMenuExtension;
