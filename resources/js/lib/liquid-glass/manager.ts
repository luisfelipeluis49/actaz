/**
 * The one WebGL2 context the whole app may use for glass (pattern from the upstream engine:
 * a single shared context draws every surface and copies the result into the surface's own 2D
 * canvas, so a page full of glass never hits the browser's context limit). Created lazily on
 * first use; nothing here touches the DOM at import time, so it is SSR-safe.
 */
import { MAX_WEBGL_SURFACES, SurfaceBudget } from './budget';
import { GLASS_FRAGMENT_SHADER, GLASS_VERTEX_SHADER } from './shaders';

export type GlassRenderOptions = {
    width: number;
    height: number;
    devicePixelRatio: number;
    radius: number;
    /** Highlight strength: 1 for clear glass, FROSTED_STRENGTH for frosted. */
    strength: number;
    dark: boolean;
    /** Light position as a fraction of the surface (0..1). */
    light: { x: number; y: number };
};

export type GlassSlot = {
    render(target: HTMLCanvasElement, options: GlassRenderOptions): boolean;
    release(): void;
};

type CanvasFactory = () => HTMLCanvasElement | null;

type Renderer = {
    canvas: HTMLCanvasElement;
    gl: WebGL2RenderingContext;
    program: WebGLProgram;
    uniforms: Record<string, WebGLUniformLocation | null>;
};

const UNIFORMS = ['uSize', 'uCanvasHeight', 'uRadius', 'uBevel', 'uStrength', 'uLight', 'uTint', 'uDark'];

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader | null {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    return gl.getShaderParameter(shader, gl.COMPILE_STATUS) ? shader : null;
}

function link(gl: WebGL2RenderingContext): WebGLProgram | null {
    const vertex = compile(gl, gl.VERTEX_SHADER, GLASS_VERTEX_SHADER);
    const fragment = compile(gl, gl.FRAGMENT_SHADER, GLASS_FRAGMENT_SHADER);
    const program = gl.createProgram();
    if (!vertex || !fragment || !program) return null;
    gl.attachShader(program, vertex);
    gl.attachShader(program, fragment);
    gl.linkProgram(program);
    return gl.getProgramParameter(program, gl.LINK_STATUS) ? program : null;
}

function bindQuad(gl: WebGL2RenderingContext, program: WebGLProgram): void {
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const location = gl.getAttribLocation(program, 'a');
    gl.enableVertexAttribArray(location);
    gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
}

function createRenderer(canvas: HTMLCanvasElement): Renderer | null {
    const options = { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false };
    const gl = canvas.getContext('webgl2', options) as WebGL2RenderingContext | null;
    if (!gl) return null;
    const program = link(gl);
    if (!program) return null;
    gl.useProgram(program);
    bindQuad(gl, program);
    const uniforms = Object.fromEntries(UNIFORMS.map((name) => [name, gl.getUniformLocation(program, name)]));
    return { canvas, gl, program, uniforms };
}

function setUniforms(renderer: Renderer, o: GlassRenderOptions, w: number, h: number): void {
    const { gl, uniforms: u } = renderer;
    const dpr = o.devicePixelRatio;
    gl.uniform2f(u.uSize, w, h);
    gl.uniform1f(u.uCanvasHeight, renderer.canvas.height);
    gl.uniform1f(u.uRadius, Math.min(o.radius * dpr, w / 2, h / 2));
    gl.uniform1f(u.uBevel, Math.max(6 * dpr, Math.min(w, h) * 0.12));
    gl.uniform1f(u.uStrength, o.strength);
    gl.uniform2f(u.uLight, o.light.x, o.light.y);
    gl.uniform3f(u.uTint, o.dark ? 0.85 : 0.98, o.dark ? 0.8 : 0.95, o.dark ? 0.7 : 0.88);
    gl.uniform1f(u.uDark, o.dark ? 1 : 0);
}

function draw(renderer: Renderer, target: HTMLCanvasElement, o: GlassRenderOptions): boolean {
    const w = Math.max(1, Math.round(o.width * o.devicePixelRatio));
    const h = Math.max(1, Math.round(o.height * o.devicePixelRatio));
    const { gl, canvas } = renderer;
    if (canvas.width < w) canvas.width = w;
    if (canvas.height < h) canvas.height = h;
    gl.viewport(0, canvas.height - h, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    setUniforms(renderer, o, w, h);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    if (target.width !== w) target.width = w;
    if (target.height !== h) target.height = h;
    const ctx = target.getContext('2d');
    if (!ctx) return false;
    ctx.clearRect(0, 0, w, h);
    ctx.drawImage(canvas, 0, 0, w, h, 0, 0, w, h);
    return true;
}

export class GlassManager {
    private renderer: Renderer | null = null;
    private probed = false;
    private lost = false;
    private readonly listeners = new Set<() => void>();
    readonly budget: SurfaceBudget;
    /** How many WebGL2 contexts this manager created: never more than one. */
    contextsCreated = 0;

    constructor(
        private readonly createCanvas: CanvasFactory,
        limit: number = MAX_WEBGL_SURFACES,
    ) {
        this.budget = new SurfaceBudget(limit);
    }

    /** Whether WebGL2 works here. Creates the shared context on first call. */
    available(): boolean {
        if (!this.probed) this.init();
        return this.renderer !== null && !this.lost;
    }

    /** A slot in the shared context, or null (no WebGL2, context lost, or budget spent). */
    acquire(): GlassSlot | null {
        if (!this.available()) return null;
        const id = this.budget.take();
        if (id === null) return null;
        let released = false;
        return {
            render: (target, options) => !released && this.renderInto(target, options),
            release: () => {
                if (!released) this.budget.give(id);
                released = true;
            },
        };
    }

    /** Notified when the context is lost: surfaces drop to CSS glass. */
    subscribe(listener: () => void): () => void {
        this.listeners.add(listener);
        return () => this.listeners.delete(listener);
    }

    private renderInto(target: HTMLCanvasElement, options: GlassRenderOptions): boolean {
        if (!this.renderer || this.lost) return false;
        return draw(this.renderer, target, options);
    }

    private init(): void {
        this.probed = true;
        const canvas = this.createCanvas();
        if (!canvas) return;
        canvas.addEventListener?.('webglcontextlost', (event) => this.onLost(event));
        this.renderer = createRenderer(canvas);
        if (this.renderer) this.contextsCreated += 1;
    }

    private onLost(event: Event): void {
        event.preventDefault();
        this.lost = true;
        this.budget.clear();
        this.listeners.forEach((listener) => listener());
    }
}

function browserCanvas(): HTMLCanvasElement | null {
    return typeof document === 'undefined' ? null : document.createElement('canvas');
}

let shared: GlassManager | null = null;

/** The app-wide singleton. */
export function getGlassManager(): GlassManager {
    shared ??= new GlassManager(browserCanvas);
    return shared;
}

/** Tests only: replace the singleton (e.g. with a fake canvas factory). */
export function setGlassManagerForTesting(manager: GlassManager | null): void {
    shared = manager;
}
