import { Link } from '@inertiajs/react';
import { useEffect, useState, type ReactNode } from 'react';

import { usePublicSite } from './publicSite';

const STORAGE_KEY = 'actaz-site-cookie-notice-v2';

/**
 * Informational cookie notice, floating so it never shifts the page layout. It asks for no choice: the session cookie is technical and the Contact page of a
 * firm with a published address always loads the Google Maps embed. Dismissal is remembered in local storage.
 */
export function PrivacyNoticeProvider({ children }: { children: ReactNode }) {
    // Hidden until the stored dismissal is read, so returning visitors don't see it flash.
    const [visible, setVisible] = useState(false);
    const { address } = usePublicSite();

    useEffect(() => {
        try {
            setVisible(localStorage.getItem(STORAGE_KEY) === null);
        } catch {
            setVisible(true);
        }
    }, []);

    const dismiss = () => {
        try {
            localStorage.setItem(STORAGE_KEY, 'dismissed');
        } catch {
            // Storage may be disabled; the notice closes for this page view.
        }
        setVisible(false);
    };

    return (
        <>
            {visible && (
                <section
                    aria-label="Aviso de cookies"
                    className="fixed bottom-4 left-4 right-24 z-[60] max-h-[70dvh] overflow-y-auto border border-gold/40 bg-navy-deep p-5 text-white shadow-lg sm:right-auto sm:max-w-md"
                >
                    <div className="flex flex-col gap-4">
                        <p className="text-sm leading-relaxed">
                            Usamos um cookie técnico de sessão para o funcionamento do site.{' '}
                            {address && 'A página de contato exibe um mapa do Google, que pode usar cookies próprios. '}
                            Saiba mais na{' '}
                            <Link className="underline underline-offset-2" href="/privacidade">
                                Política de Privacidade
                            </Link>
                            .
                        </p>
                        <button
                            type="button"
                            onClick={dismiss}
                            className="shrink-0 self-start bg-white px-4 py-2 text-sm font-semibold text-navy-deep hover:bg-sand focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-gold"
                        >
                            Entendi
                        </button>
                    </div>
                </section>
            )}
            {children}
        </>
    );
}
