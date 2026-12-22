/** Average width of a character of the tile's bold figures, in ems. */
const CHARACTER = 0.57;

type FigureProps = {
    children: string;
    /** Characters to make room for: the longest amount of the row of tiles, so that all have one size. */
    room?: number;
    /** Part of the size that fits, when the size itself says how large the amount is. */
    size?: number;
};

/**
 * An amount in a `Stat` that would rather shrink than leave its tile: "R$ 1.234.567,89" in one of four
 * tiles on a small screen. The tile needs the class `@container`.
 */
export function Figure({ children, room = children.length, size = 1 }: FigureProps) {
    const fitting = 100 / (room * CHARACTER);
    return (
        <span style={{ fontSize: `calc(${size.toFixed(2)} * min(1em, ${fitting.toFixed(2)}cqw))` }}>{children}</span>
    );
}

export const longest = (texts: string[]) => Math.max(...texts.map((text) => text.length));
