/** How many surfaces may use the WebGL2 optics layer at once, app-wide. The rest use CSS glass. */
export const MAX_WEBGL_SURFACES = 6;

/** A fixed pool of slots. Pure, so the budget rule is testable without a GPU. */
export class SurfaceBudget {
    private readonly held = new Set<number>();
    private nextId = 1;

    constructor(readonly limit: number = MAX_WEBGL_SURFACES) {}

    /** A slot id, or null when the budget is spent. */
    take(): number | null {
        if (this.held.size >= this.limit) return null;
        const id = this.nextId++;
        this.held.add(id);
        return id;
    }

    give(id: number): void {
        this.held.delete(id);
    }

    clear(): void {
        this.held.clear();
    }

    get used(): number {
        return this.held.size;
    }
}
