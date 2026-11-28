/**
 * Local ports for the dev server and the production preview.
 *
 * Parallel worktrees run their own pair so two agents never point Playwright at
 * each other's build (docs/agents/parallel-work.md). The defaults match the
 * main checkout; a worktree sets `POCKETLIBRARY_DEV_PORT` and
 * `POCKETLIBRARY_PREVIEW_PORT` when it runs.
 */
export const DEV_PORT = Number(process.env.POCKETLIBRARY_DEV_PORT ?? 1420);
export const PREVIEW_PORT = Number(
  process.env.POCKETLIBRARY_PREVIEW_PORT ?? 1421,
);
