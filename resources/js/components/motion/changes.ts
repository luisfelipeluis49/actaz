/** What a batch of mutation records did to a screen, told the way the user sees it (#405). */

/** A part that left, the element it stood in and what followed it there. */
export type Gone = {
    part: HTMLElement;
    parent: HTMLElement;
    next: Node | null;
    /** It is still in the page, with `hidden`: a tab's panel, a step. */
    hidden?: boolean;
};

export type Changes = {
    /** Elements whose own words changed, outermost only. */
    words: HTMLElement[];
    /** Parts that joined the page. */
    joined: HTMLElement[];
    /** Parts that left it. */
    gone: Gone[];
};

/** Copies on their way out are inert: they are not content. */
export const isCopy = (node: Node) => node.nodeType === Node.ELEMENT_NODE && (node as Element).hasAttribute('inert');
/** Shown over the page, not in it: a copy of the page around them must not bring them along. */
const isApart = (node: Node) => isCopy(node) || node.nodeName === 'DIALOG';
const isPart = (node: Node): node is HTMLElement => node.nodeType === Node.ELEMENT_NODE && !isCopy(node);
/** The rows of a list that moves by itself (rows.ts). */
const isLively = (target: Node) => (target as Element).hasAttribute?.('data-lively') ?? false;

/** What followed a node that left, skipping what left with it. */
function follower(node: Node | null, parent: Node, after: Map<Node, Node | null>): Node | null {
    let next = node;
    while (next && next.parentNode !== parent) next = after.get(next) ?? null;
    return next;
}

function outermost(elements: Iterable<HTMLElement>): HTMLElement[] {
    const all = Array.from(elements);
    return all.filter((element) => !all.some((other) => other !== element && other.contains(element)));
}

/** Parts whose `hidden` changed, by whether they are hidden now. It is the only attribute that is watched. */
function turnsIn(records: MutationRecord[]): { shown: HTMLElement[]; hid: HTMLElement[] } {
    const before = new Map<HTMLElement, boolean>();
    for (const { type, target, oldValue } of records) {
        const part = target as HTMLElement;
        if (type === 'attributes' && !before.has(part)) before.set(part, oldValue !== null);
    }
    const turned = Array.from(before).filter(([part, was]) => part.isConnected && was !== part.hasAttribute('hidden'));
    const parts = (was: boolean) => turned.filter(([, wasHidden]) => wasHidden === was).map(([part]) => part);
    return { shown: parts(true), hid: parts(false) };
}

export function changesIn(records: MutationRecord[]): Changes {
    const words = new Set<HTMLElement>();
    const joined = new Set<HTMLElement>();
    const left = new Map<HTMLElement, MutationRecord>();
    const after = new Map<Node, Node | null>();
    for (const record of records) {
        const { type, target, addedNodes, removedNodes, nextSibling } = record;
        if (type === 'attributes') continue;
        if (type === 'characterData') {
            if (target.parentElement) words.add(target.parentElement);
            continue;
        }
        for (const node of removedNodes) {
            after.set(node, nextSibling);
            if (isPart(node) && !isLively(target)) left.set(node, record);
            else if (node.nodeType === Node.TEXT_NODE) words.add(target as HTMLElement);
        }
        for (const node of addedNodes) {
            if (isPart(node) && !isLively(target)) joined.add(node);
            else if (node.nodeType === Node.TEXT_NODE) words.add(target as HTMLElement);
        }
    }
    /* What changed inside a part that arrives, or that leaves by hiding, goes with that part. */
    const { shown, hid } = turnsIn(records);
    const arrived = [...joined, ...shown].filter((part) => part.isConnected && !left.has(part));
    const within = (element: Element, parts: Element[]) => parts.some((part) => part.contains(element));
    const alone = (element: Element) => !within(element, arrived) && !within(element, hid);
    const reworded = outermost(Array.from(words).filter((element) => element.isConnected && alone(element)));
    const gone = Array.from(left, ([part, { target, nextSibling }]) => {
        const parent = target as HTMLElement;
        return { part, parent, next: follower(nextSibling, parent, after) };
    }).filter(({ part, parent }) => !part.isConnected && parent.isConnected && alone(parent));
    const turned = hid.map((part) => ({ part, parent: part.parentElement as HTMLElement, next: part, hidden: true }));
    return {
        words: reworded,
        joined: outermost(arrived).filter((part) => !within(part, reworded)),
        gone: [...gone, ...turned].filter(({ parent }) => !within(parent, reworded)),
    };
}

/** Rebuilds nodes as they were before the changes in `records`. */
export function pastOf(records: MutationRecord[]): (node: Node) => Node {
    const words = new Map<Node, string>();
    const children = new Map<Node, Node[]>();
    for (const { type, target, oldValue, addedNodes, removedNodes, nextSibling } of [...records].reverse()) {
        if (type === 'attributes') continue;
        if (type === 'characterData') {
            words.set(target, oldValue ?? '');
            continue;
        }
        const added = new Set<Node>(addedNodes);
        const nodes = (children.get(target) ?? Array.from(target.childNodes)).filter((node) => !added.has(node));
        const at = nextSibling ? nodes.indexOf(nextSibling as ChildNode) : -1;
        nodes.splice(at < 0 ? nodes.length : at, 0, ...removedNodes);
        children.set(target, nodes);
    }
    const before = (node: Node): Node => {
        const copy = node.cloneNode(false);
        const old = words.get(node);
        if (old !== undefined) copy.nodeValue = old;
        for (const child of children.get(node) ?? Array.from(node.childNodes)) {
            if (!isApart(child)) copy.appendChild(before(child));
        }
        return copy;
    };
    return before;
}
