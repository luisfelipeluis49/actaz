import { useForm } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { initialChatState, transitionChat } from './chatbot-state.js';
import { RATE_LIMIT_MESSAGE } from './form';

type Faq = { question: string; answer: string };
type Extractor = (text: string, options?: { pooling?: string; normalize?: boolean }) => Promise<{ data: Float32Array }>;

let extractorPromise: Promise<Extractor> | undefined;
function loadExtractor() {
    if (!extractorPromise) {
        extractorPromise = import('@huggingface/transformers')
            .then(async ({ pipeline, env }) => {
                env.useBrowserCache = true;
                env.useWasmCache = true;
                const extractor = await pipeline('feature-extraction', 'Xenova/multilingual-e5-small', { dtype: 'q8' });
                return extractor as unknown as Extractor;
            })
            .catch((error) => {
                extractorPromise = undefined;
                throw error;
            });
    }
    return extractorPromise;
}

function cosine(a: Float32Array, b: Float32Array) {
    let dot = 0;
    let aa = 0;
    let bb = 0;
    for (let i = 0; i < a.length; i++) {
        dot += a[i]! * b[i]!;
        aa += a[i]! * a[i]!;
        bb += b[i]! * b[i]!;
    }
    return dot / (Math.sqrt(aa) * Math.sqrt(bb));
}

async function cachedFaqVectors(entries: Faq[], extractor: Extractor) {
    const compute = () =>
        Promise.all(
            entries.map(async (item) => {
                const result = await extractor(`passage: ${item.question} ${item.answer}`, {
                    pooling: 'mean',
                    normalize: true,
                });
                return result.data;
            }),
        );
    let db: IDBDatabase | undefined;
    try {
        const cacheKey = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(JSON.stringify(entries)));
        const id = Array.from(new Uint8Array(cacheKey), (byte) => byte.toString(16).padStart(2, '0')).join('');
        const database = await new Promise<IDBDatabase>((resolve, reject) => {
            const request = indexedDB.open('actaz-chatbot', 1);
            request.onupgradeneeded = () => request.result.createObjectStore('faq-vectors');
            request.onsuccess = () => resolve(request.result);
            request.onerror = () => reject(request.error);
        });
        db = database;
        const stored = await new Promise<number[][] | undefined>((resolve, reject) => {
            const request = database.transaction('faq-vectors').objectStore('faq-vectors').get(id);
            request.onsuccess = () => resolve(request.result as number[][] | undefined);
            request.onerror = () => reject(request.error);
        });
        if (stored) return stored.map((vector) => Float32Array.from(vector));
        const vectors = await compute();
        await new Promise<void>((resolve, reject) => {
            const request = database
                .transaction('faq-vectors', 'readwrite')
                .objectStore('faq-vectors')
                .put(
                    vectors.map((vector) => Array.from(vector)),
                    id,
                );
            request.onsuccess = () => resolve();
            request.onerror = () => reject(request.error);
        });
        return vectors;
    } catch {
        return compute();
    } finally {
        db?.close();
    }
}

/** Browser-only semantic FAQ matching; visitor questions never leave this device. */
export default function WebsiteChatbot() {
    const [open, setOpen] = useState(false);
    const [question, setQuestion] = useState('');
    const [answer, setAnswer] = useState('');
    const [busy, setBusy] = useState(false);
    const [faq, setFaq] = useState<Faq[]>([]);
    const [chat, setChat] = useState(initialChatState);
    const [fieldValue, setFieldValue] = useState('');
    const [faqVectors, setFaqVectors] = useState<Float32Array[] | null>(null);
    const [message, setMessage] = useState('');
    const triggerRef = useRef<HTMLButtonElement>(null);
    const fieldRef = useRef<HTMLInputElement | HTMLTextAreaElement>(null);
    const questionRef = useRef<HTMLInputElement>(null);
    const form = useForm({ name: '', email: '', subject: '', description: '', lgpd_consent: false });
    const [rateLimited, setRateLimited] = useState(false);
    const sendRef = useRef<HTMLButtonElement>(null);

    // The send button is disabled while sending, which drops focus to <body>; return it once sending ends.
    const wasSending = useRef(false);
    useEffect(() => {
        const finished = wasSending.current && !form.processing;
        wasSending.current = form.processing;
        if (finished && document.activeElement === document.body) sendRef.current?.focus();
    }, [form.processing]);

    useEffect(() => {
        if (!open) return;
        if (chat.phase === 'triage') fieldRef.current?.focus();
        else if (chat.phase === 'faq') questionRef.current?.focus();
    }, [open, chat.phase, chat.step]);

    async function ask() {
        const text = question.trim();
        if (!text) return;
        setBusy(true);
        setAnswer('');
        try {
            const entries = faq.length
                ? faq
                : await fetch('/chatbot/faq', { cache: 'force-cache' }).then((r) => {
                      if (!r.ok) throw new Error('FAQ indisponível');
                      return r.json() as Promise<Faq[]>;
                  });
            setFaq(entries);
            const extractor = await loadExtractor();
            const vectors = faqVectors ?? (await cachedFaqVectors(entries, extractor));
            setFaqVectors(vectors);
            const result = await extractor(`query: ${text}`, { pooling: 'mean', normalize: true });
            let best = -1;
            let score = -1;
            vectors.forEach((vector, index) => {
                const candidate = cosine(result.data, vector);
                if (candidate > score) {
                    score = candidate;
                    best = index;
                }
            });
            if (best >= 0 && score >= 0.62) setAnswer(entries[best]!.answer);
            else setChat((state) => transitionChat(state, { type: 'start-triage' }));
        } catch {
            setAnswer(
                'Não foi possível carregar a busca agora. Você pode falar diretamente com a equipe pelo formulário.',
            );
        } finally {
            setBusy(false);
        }
    }

    function answerStep(event: React.FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const field = ['name', 'email', 'subject', 'description'][chat.step]! as
            | 'name'
            | 'email'
            | 'subject'
            | 'description';
        setChat((state) => transitionChat(state, { type: 'answer', value: fieldValue }));
        form.setData(field, fieldValue);
        setFieldValue('');
    }

    function submitLead(event: React.FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.post('/chatbot/leads', {
            onStart: () => setRateLimited(false),
            onHttpException: (response) => {
                if (response.status !== 429) return;
                setRateLimited(true);
                return false;
            },
            onSuccess: () => {
                setChat({ phase: 'complete', step: 0, values: { name: '', email: '', subject: '', description: '' } });
                form.reset();
                setMessage('Recebemos seus dados. Em breve entraremos em contato.');
            },
        });
    }

    function restart() {
        setChat(initialChatState);
        setQuestion('');
        setAnswer('');
        setFieldValue('');
        form.reset();
    }

    const currentField = ['name', 'email', 'subject', 'description'][chat.step]!;
    const labels: Record<string, string> = {
        name: 'Seu nome',
        email: 'Seu e-mail',
        subject: 'Assunto',
        description: 'Como podemos ajudar?',
    };

    return (
        <div className="fixed right-4 bottom-4 z-40 font-body">
            {open && (
                <section
                    id="website-chatbot-panel"
                    role="dialog"
                    aria-modal="false"
                    aria-labelledby="website-chatbot-title"
                    onKeyDown={(event) => {
                        if (event.key === 'Escape') {
                            setOpen(false);
                            triggerRef.current?.focus();
                        }
                    }}
                    className="mb-3 max-h-[80dvh] w-[min(22rem,calc(100dvw-2rem))] overflow-auto rounded-xl border border-stone-200 bg-white p-4 text-ink shadow-xl"
                >
                    <div className="mb-3 flex items-center justify-between">
                        <h2 id="website-chatbot-title" className="font-display text-lg">
                            Como podemos ajudar?
                        </h2>
                        <button
                            type="button"
                            onClick={() => {
                                setOpen(false);
                                triggerRef.current?.focus();
                            }}
                            aria-label="Fechar assistente"
                        >
                            ×
                        </button>
                    </div>
                    <p className="mb-3 text-sm">Assistente informativo. Não oferece aconselhamento jurídico.</p>
                    {chat.phase === 'faq' && (
                        <>
                            <form
                                onSubmit={(event) => {
                                    event.preventDefault();
                                    void ask();
                                }}
                                className="flex gap-2"
                            >
                                <label className="sr-only" htmlFor="chatbot-question">
                                    Sua dúvida
                                </label>
                                <input
                                    ref={questionRef}
                                    id="chatbot-question"
                                    maxLength={1000}
                                    value={question}
                                    onChange={(event) => setQuestion(event.target.value)}
                                    className="min-w-0 flex-1 rounded border border-stone-300 px-3 py-2"
                                    placeholder="Digite sua dúvida"
                                />
                                <button className="rounded bg-navy px-3 text-white disabled:opacity-50" disabled={busy}>
                                    {busy ? '…' : 'Enviar'}
                                </button>
                            </form>
                            {busy && (
                                <p role="status" aria-live="polite" className="mt-2 text-sm">
                                    Preparando a busca local…
                                </p>
                            )}
                            {answer && (
                                <p role="status" className="mt-3 text-sm">
                                    {answer}
                                </p>
                            )}
                            <div className="mt-3 flex flex-wrap gap-3 text-sm">
                                <button
                                    type="button"
                                    className="underline"
                                    onClick={() => setChat((state) => transitionChat(state, { type: 'start-triage' }))}
                                >
                                    Prefiro falar com a equipe
                                </button>
                                <a className="underline" href="/contato">
                                    Ir ao formulário de contato
                                </a>
                            </div>
                        </>
                    )}
                    {chat.phase === 'triage' && (
                        <form onSubmit={answerStep} className="flex flex-col gap-2">
                            <label htmlFor="chatbot-step">{labels[currentField]}</label>
                            {currentField === 'description' ? (
                                <textarea
                                    ref={fieldRef as React.RefObject<HTMLTextAreaElement>}
                                    id="chatbot-step"
                                    required
                                    maxLength={5000}
                                    value={fieldValue}
                                    onChange={(event) => setFieldValue(event.target.value)}
                                    className="rounded border border-stone-300 px-3 py-2"
                                />
                            ) : (
                                <input
                                    ref={fieldRef as React.RefObject<HTMLInputElement>}
                                    id="chatbot-step"
                                    required
                                    type={currentField === 'email' ? 'email' : 'text'}
                                    autoComplete={
                                        currentField === 'email'
                                            ? 'email'
                                            : currentField === 'name'
                                              ? 'name'
                                              : undefined
                                    }
                                    maxLength={currentField === 'name' ? 120 : 255}
                                    value={fieldValue}
                                    onChange={(event) => setFieldValue(event.target.value)}
                                    className="rounded border border-stone-300 px-3 py-2"
                                />
                            )}
                            <button className="rounded bg-navy px-3 py-2 text-white">Continuar</button>
                        </form>
                    )}
                    {chat.phase === 'ready' && (
                        <form onSubmit={submitLead} className="flex flex-col gap-3 text-sm">
                            <p>Confira e autorize o envio dos seus dados à equipe do escritório.</p>
                            {rateLimited && <p role="alert">{RATE_LIMIT_MESSAGE}</p>}
                            {Object.entries(form.errors).length > 0 && (
                                <div role="alert">
                                    <p>Revise os dados antes de enviar:</p>
                                    <ul className="list-disc pl-5">
                                        {Object.entries(form.errors).map(([field, error]) => (
                                            <li key={field}>{error}</li>
                                        ))}
                                    </ul>
                                </div>
                            )}
                            <button
                                type="button"
                                className="self-start underline"
                                onClick={() => {
                                    setFieldValue(chat.values.name);
                                    setChat((state) => transitionChat(state, { type: 'edit' }));
                                }}
                            >
                                Editar dados
                            </button>
                            <label className="flex items-start gap-2">
                                <input
                                    type="checkbox"
                                    required
                                    checked={form.data.lgpd_consent}
                                    onChange={(event) => form.setData('lgpd_consent', event.target.checked)}
                                />
                                Autorizo o contato e o tratamento dos dados para responder a esta solicitação.
                            </label>
                            <button
                                ref={sendRef}
                                disabled={form.processing}
                                className="rounded bg-navy px-3 py-2 text-white"
                            >
                                {form.processing ? 'Enviando…' : 'Enviar solicitação'}
                            </button>
                        </form>
                    )}
                    {chat.phase === 'complete' && (
                        <div>
                            <p role="status">{message}</p>
                            <button type="button" className="mt-3 underline" onClick={restart}>
                                Iniciar nova conversa
                            </button>
                        </div>
                    )}
                </section>
            )}
            <button
                ref={triggerRef}
                type="button"
                aria-expanded={open}
                aria-controls="website-chatbot-panel"
                onClick={() => setOpen((value) => !value)}
                className="ml-auto flex size-14 items-center justify-center rounded-full bg-navy text-2xl text-white shadow-lg"
                aria-label={open ? 'Fechar assistente' : 'Abrir assistente'}
            >
                {open ? '×' : '💬'}
            </button>
        </div>
    );
}
