/** Movement for the ERP (#391): one tempo, one mechanism per kind of change. See docs/design/design-system.md. */
export { arrive } from './arrive';
export { cascade } from './cascade';
export { dissolve } from './dissolve';
export { closeRoom, followHeight, makeRoom } from './flow';
export { Lively } from './Lively';
export { enliven, useLively } from './rows';
export { enterScreen, visitOptions } from './pageTurn';
export { Pop } from './Pop';
export { Reveal, SmoothHeight, useRoom } from './Reveal';
export { soften } from './soften';
export { fold, grow, type GrowOptions } from './surface';
export { Swap } from './Swap';
export { canAnimate, FADE_IN, FADE_OUT, TEMPO } from './tempo';
export { sharedTrail, Thumb, type ThumbTrail } from './Thumb';
export { Unfold, type UnfoldProps } from './Unfold';
export { useSurface } from './useSurface';
