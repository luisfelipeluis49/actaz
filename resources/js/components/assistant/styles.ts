/** Looks shared by several parts of the assistant. */

/** A quiet action inside a text. */
export const textButton =
    'ax-focus-ring cursor-pointer rounded-sm text-[0.8125rem] font-medium text-foreground underline decoration-foreground/25 underline-offset-3 transition-colors duration-150 hover:decoration-foreground';

/** The same with words that change (`Swap`): their box does not take the line under them from the button. */
export const swapButton =
    'ax-focus-ring group cursor-pointer rounded-sm text-[0.8125rem] font-medium whitespace-nowrap text-foreground';
export const swapWords =
    'underline decoration-foreground/25 underline-offset-3 transition-colors duration-150 group-hover:decoration-foreground';

/** The column every part of a card stands in: under its title, right of the line of its steps. */
export const cardColumn = 'pr-3 pl-[2.625rem]';

/** The same for what came of a task. */
export const resultColumn = `${cardColumn} pt-3.5`;
/** On a wide page it is the right half of the card, level with the left one. */
export const wideResultColumn = `${resultColumn} xl:pt-0 xl:pl-2`;
