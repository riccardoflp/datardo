/**
 * Feature: window.placement
 *
 * The smallest size of the window, which the window's own frame keeps too (`window.frame`); the core decides its size
 * and place at start (`core/features/src/window/placement.rs`).
 */

/** The smallest window, on every platform (`window.frame`). */
export const minimumSize = { width: 640, height: 400 } as const;
