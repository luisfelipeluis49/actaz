import { Link } from '@inertiajs/react';
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';

type Consent = { necessary: true; googleMaps: boolean };
type ConsentContextValue = { consent: Consent | null; openPreferences: () => void };

const STORAGE_KEY = 'actaz-site-consent-v1';
const ConsentContext = createContext<ConsentContextValue>({ consent: null, openPreferences: () => {} });

export function PrivacyConsentProvider({ children }: { children: ReactNode }) {
    const [consent, setConsent] = useState<Consent | null>(null);
    const [preferencesOpen, setPreferencesOpen] = useState(false);
    const firstActionRef = useRef<HTMLButtonElement>(null);
    const returnFocusRef = useRef<HTMLElement | null>(null);

    useEffect(() => {
        try {
            const stored = localStorage.getItem(STORAGE_KEY);
            if (stored) {
                const parsed: unknown = JSON.parse(stored);
                if (
                    typeof parsed === 'object' &&
                    parsed !== null &&
                    'googleMaps' in parsed &&
                    typeof parsed.googleMaps === 'boolean'
                ) {
                    setConsent({ necessary: true, googleMaps: parsed.googleMaps });
                }
            }
        } catch {
            // Storage may be disabled; the notice remains available for this visit.
        }
    }, []);

    useEffect(() => {
        if (preferencesOpen) {
            firstActionRef.current?.focus();
        } else if (returnFocusRef.current?.isConnected) {
            returnFocusRef.current.focus();
            returnFocusRef.current = null;
        }
    }, [preferencesOpen]);

    const value = useMemo(
        () => ({
            consent,
            openPreferences: () => {
                returnFocusRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
                setPreferencesOpen(true);
            },
        }),
        [consent],
    );
    const save = (googleMaps: boolean) => {
        const next = { necessary: true as const, googleMaps };
        try {
            localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
        } catch {
            // The current choice still applies for this page when storage is unavailable.
        }
        setConsent(next);
        setPreferencesOpen(false);
    };

    return (
        <ConsentContext.Provider value={value}>
            {(consent === null || preferencesOpen) && (
                <section
                    aria-label="Preferências de privacidade"
                    aria-live="polite"
                    className="sticky top-0 z-[60] max-h-[70dvh] overflow-y-auto border-b border-gold/40 bg-navy-deep p-5 text-white shadow-lg sm:p-7"
                >
                    <div className="mx-auto flex max-w-6xl flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
                        <div className="max-w-3xl">
                            <h2 className="font-display text-xl">Privacidade e conteúdo externo</h2>
                            <p className="mt-2 text-sm leading-relaxed">
                                Usamos armazenamento local para lembrar sua escolha. O mapa do Google só é carregado se
                                você permitir. Consulte a{' '}
                                <Link className="underline underline-offset-2" href="/privacidade">
                                    Política de Privacidade
                                </Link>
                                .
                            </p>
                        </div>
                        <div className="flex flex-wrap gap-3">
                            <button
                                ref={firstActionRef}
                                type="button"
                                onClick={() => save(false)}
                                className="border border-white/70 px-4 py-2 text-sm hover:bg-white/10 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-gold"
                            >
                                Recusar mapa
                            </button>
                            <button
                                type="button"
                                onClick={() => save(true)}
                                className="bg-white px-4 py-2 text-sm font-semibold text-navy-deep hover:bg-sand focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-gold"
                            >
                                Permitir mapa
                            </button>
                        </div>
                    </div>
                </section>
            )}
            {children}
        </ConsentContext.Provider>
    );
}

export function usePrivacyConsent() {
    return useContext(ConsentContext);
}
