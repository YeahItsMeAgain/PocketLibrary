/**
 * The browser mock of the platform seam, kept behind one entry point so callers
 * cannot tell how the adapter and its fixtures are divided.
 */
export { MOCK_APP_INFO, mockConfig } from "./fixtures";
export type {
  MockConfig,
  MockEnrichmentConfig,
  MockSpineConfig,
  MockUpdateConfig,
} from "./fixtures";
export type { MockAlignConfig } from "./align";
export { mockAlignmentArtifact } from "./align";
export type { MockPacksConfig } from "./packs";
export { createMockPlatform } from "./platform";
