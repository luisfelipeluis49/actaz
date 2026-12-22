import {
    createContext,
    type KeyboardEvent,
    type ReactNode,
    useCallback,
    useContext,
    useEffect,
    useMemo,
    useRef,
    useState,
} from 'react';

import { useRoom } from '../motion/Reveal';
import { cn } from './cn';
import { GlassSurface } from './GlassSurface';
import { CloseIcon } from './icons';

export type ToastTone = 'info' | 'success' | 'warning' | 'danger';

export type ToastInput = {
    title: string;
    description?: string;
    tone?: ToastTone;
    /** Milliseconds before it closes by itself. `danger` toasts stay until dismissed (WCAG 2.2.1). */
    duration?: number;
};

export type ToastItem = Required<Pick<ToastInput, 'title' | 'tone'>> & ToastInput & { id: number };

type ToastApi = { notify: (toast: ToastInput) => number; dismiss: (id: number) => void };

const ToastContext = createContext<ToastApi | null>(null);

export const DEFAULT_TOAST_DURATION = 6000;

const TONE_BAR: Record<ToastTone, string> = {
    info: 'bg-info',
    success: 'bg-success',
    warning: 'bg-warning',
    danger: 'bg-danger',
};

/** Which live region announces a tone: errors interrupt (`alert`), the rest wait (`status`). */
export function toastRegion(tone: ToastTone): 'alert' | 'status' {
    return tone === 'danger' ? 'alert' : 'status';
}

function useAutoDismiss(toast: ToastItem, dismiss: (id: number) => void, paused: boolean) {
    const duration = toast.duration ?? (toast.tone === 'danger' ? 0 : DEFAULT_TOAST_DURATION);
    useEffect(() => {
        if (paused || duration <= 0 || !Number.isFinite(duration)) return undefined;
        const timer = setTimeout(() => dismiss(toast.id), duration);
        return () => clearTimeout(timer);
    }, [toast.id, duration, paused, dismiss]);
}

function DismissButton({ onClick }: { onClick: () => void }) {
    return (
        <button
            type="button"
            onClick={onClick}
            aria-label="Fechar notificação"
            className="ax-focus-ring h-fit rounded-control p-1 text-foreground-muted hover:text-foreground"
        >
            <CloseIcon />
        </button>
    );
}

/** Hover or focus pauses the auto-dismiss timer (WCAG 2.2.1 Timing Adjustable). */
function usePause() {
    const [paused, setPaused] = useState(false);
    const handlers = {
        onPointerEnter: () => setPaused(true),
        onPointerLeave: () => setPaused(false),
        onFocus: () => setPaused(true),
        onBlur: () => setPaused(false),
    };
    return [paused, handlers] as const;
}

function ToastCard({ toast, dismiss }: { toast: ToastItem; dismiss: (id: number) => void }) {
    const [paused, pauseHandlers] = usePause();
    const ref = useRef<HTMLElement>(null);
    useRoom(ref);
    useAutoDismiss(toast, dismiss, paused);
    const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
        if (event.key === 'Escape') dismiss(toast.id);
    };
    return (
        <GlassSurface
            {...pauseHandlers}
            ref={ref}
            as="div"
            level="frosted"
            radius={12}
            data-tone={toast.tone}
            onKeyDown={onKeyDown}
            className="ax-toast pointer-events-auto flex w-full gap-3 overflow-hidden rounded-card py-3 pr-3 pl-0"
        >
            <span aria-hidden="true" className={cn('w-1 shrink-0 rounded-r', TONE_BAR[toast.tone])} />
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <p className="text-sm font-semibold text-foreground">{toast.title}</p>
                {toast.description && <p className="text-sm text-foreground-muted">{toast.description}</p>}
            </div>
            <DismissButton onClick={() => dismiss(toast.id)} />
        </GlassSurface>
    );
}

/** A live region that is always mounted, so screen readers announce what is added to it. */
function ToastRegion({
    role,
    toasts,
    dismiss,
}: {
    role: 'alert' | 'status';
    toasts: ToastItem[];
    dismiss: (id: number) => void;
}) {
    return (
        <div
            role={role}
            aria-live={role === 'alert' ? 'assertive' : 'polite'}
            aria-atomic="false"
            className="flex flex-col gap-2"
        >
            {toasts.map((toast) => (
                <ToastCard key={toast.id} toast={toast} dismiss={dismiss} />
            ))}
        </div>
    );
}

/** Mount once near the app root. Renders two live regions (alert for errors, status for the rest). */
export function ToastProvider({ children }: { children: ReactNode }) {
    const [toasts, setToasts] = useState<ToastItem[]>([]);
    const nextId = useRef(1);
    const dismiss = useCallback((id: number) => setToasts((all) => all.filter((toast) => toast.id !== id)), []);
    const notify = useCallback((input: ToastInput) => {
        const id = nextId.current++;
        setToasts((all) => [...all, { ...input, tone: input.tone ?? 'info', id }]);
        return id;
    }, []);
    const api = useMemo(() => ({ notify, dismiss }), [notify, dismiss]);
    return (
        <ToastContext.Provider value={api}>
            {children}
            <div
                aria-label="Notificações"
                role="region"
                className="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[min(24rem,calc(100%-2rem))] flex-col gap-2"
            >
                <ToastRegion
                    role="alert"
                    toasts={toasts.filter((t) => toastRegion(t.tone) === 'alert')}
                    dismiss={dismiss}
                />
                <ToastRegion
                    role="status"
                    toasts={toasts.filter((t) => toastRegion(t.tone) === 'status')}
                    dismiss={dismiss}
                />
            </div>
        </ToastContext.Provider>
    );
}

export function useToast(): ToastApi {
    const api = useContext(ToastContext);
    if (!api) throw new Error('useToast must be used inside <ToastProvider>.');
    return api;
}
