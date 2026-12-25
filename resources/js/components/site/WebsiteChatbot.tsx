import { useForm } from '@inertiajs/react';
import { IntakeOptIn, PrivacyAcknowledgment, SensitiveDataNotice } from '../crm/IntakeConsent';
import { chatbotOptionalPhone, websiteIntakeOptions } from '../../i18n/crm';
import { useEffect, useRef, useState } from 'react';

import { initialChatState, transitionChat } from './chatbot-state.js';
import { RATE_LIMIT_MESSAGE } from './form';
import PublicSiteIdentity, { type PublicIdentity } from './PublicSiteIdentity';
import { siteIdentityText } from '../../i18n/siteIdentity';

type ChatTurn = { role: 'user' | 'assistant'; content: string };

const welcome = (firmName?: string): ChatTurn => ({
    role: 'assistant',
    content: `Olá! Sou o assistente virtual ${firmName ? `de ${firmName}` : 'do escritório'}. Posso tirar dúvidas sobre o escritório, as áreas de atuação e o atendimento. Como posso ajudar?`,
});
const UNAVAILABLE =
    'Não consegui responder agora. Você pode falar com a nossa equipe pelo botão "Prefiro falar com a equipe".';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

/** Sends the question and recent conversation to the site assistant (ADR 0010) and returns its reply. */
async function askAssistant(message: string, history: ChatTurn[]): Promise<string> {
    let response: Response;
    try {
        response = await fetch('/chatbot/messages', {
            method: 'POST',
            headers: {
                Accept: 'application/json',
                'Content-Type': 'application/json',
                'X-Requested-With': 'XMLHttpRequest',
                'X-XSRF-TOKEN': xsrfToken(),
            },
            body: JSON.stringify({ message, history }),
        });
    } catch {
        return UNAVAILABLE;
    }
    if (response.status === 403) return siteIdentityText.unavailable;
    if (response.status === 429) return RATE_LIMIT_MESSAGE;
    const body = (await response.json().catch(() => null)) as {
        reply?: string;
        errors?: Record<string, string[]>;
    } | null;
    if (response.ok && body?.reply) return body.reply;
    if (response.status === 422 && body?.errors) return Object.values(body.errors).flat()[0] ?? UNAVAILABLE;
    return body?.reply ?? UNAVAILABLE;
}

/** Website assistant: answers about the firm from the site's content and hands specific cases to the team. */
type Props = { identity: PublicIdentity | null; firmName?: string };

export default function WebsiteChatbot({ identity, firmName }: Props) {
    const [open, setOpen] = useState(false);
    const [question, setQuestion] = useState('');
    const [messages, setMessages] = useState<ChatTurn[]>([welcome(firmName)]);
    const [busy, setBusy] = useState(false);
    const [chat, setChat] = useState(initialChatState);
    const [fieldValue, setFieldValue] = useState('');
    const [message, setMessage] = useState('');
    const closeRef = useRef<HTMLButtonElement>(null);
    const triggerRef = useRef<HTMLButtonElement>(null);
    const fieldRef = useRef<HTMLInputElement | HTMLTextAreaElement>(null);
    const questionRef = useRef<HTMLInputElement>(null);
    const logEndRef = useRef<HTMLDivElement>(null);
    const form = useForm({
        name: '',
        email: '',
        phone: '',
        subject: '',
        description: '',
        ...websiteIntakeOptions,
    });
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
        if (!identity) closeRef.current?.focus();
        else if (chat.phase === 'triage') fieldRef.current?.focus();
        else if (chat.phase === 'faq') questionRef.current?.focus();
    }, [open, identity, chat.phase, chat.step]);

    useEffect(() => {
        logEndRef.current?.scrollIntoView({ block: 'nearest' });
    }, [messages, busy]);

    async function ask() {
        const text = question.trim();
        if (!text || busy) return;
        const history = messages.slice(-10);
        setMessages((current) => [...current, { role: 'user', content: text }]);
        setQuestion('');
        setBusy(true);
        const reply = await askAssistant(text, history);
        setMessages((current) => [...current, { role: 'assistant', content: reply }]);
        setBusy(false);
        questionRef.current?.focus();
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
                setChat({
                    phase: 'complete',
                    step: 0,
                    values: { name: '', email: '', subject: '', description: '' },
                });
                form.reset();
                setMessage('Recebemos seus dados. Em breve entraremos em contato.');
            },
        });
    }

    function restart() {
        setChat(initialChatState);
        setQuestion('');
        setMessages([welcome(firmName)]);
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
                    aria-describedby="website-chatbot-notice"
                    onKeyDown={(event) => {
                        if (event.key === 'Escape') {
                            setOpen(false);
                            triggerRef.current?.focus();
                        }
                    }}
                    className="mb-3 flex max-h-[calc(100dvh-6rem)] w-[min(22rem,calc(100dvw-2rem))] flex-col rounded-xl border border-stone-200 bg-white text-ink shadow-xl"
                >
                    <div className="flex items-center justify-between px-4 pt-3">
                        <h2 id="website-chatbot-title" className="font-display text-lg">
                            Como podemos ajudar?
                        </h2>
                        <button
                            ref={closeRef}
                            type="button"
                            className="size-10 shrink-0 rounded focus-visible:outline-2 focus-visible:outline-navy"
                            onClick={() => {
                                setOpen(false);
                                triggerRef.current?.focus();
                            }}
                            aria-label="Fechar assistente"
                        >
                            ×
                        </button>
                    </div>
                    <p id="website-chatbot-notice" className="px-4 pb-3 text-sm">
                        {identity ? siteIdentityText.chatbotNotice : siteIdentityText.unavailable}
                    </p>
                    {identity && (
                        <div className="overflow-auto px-4 pb-4">
                            <div className="mb-3">
                                <PublicSiteIdentity identity={identity} />
                            </div>
                            {chat.phase === 'faq' && (
                                <>
                                    <div
                                        role="log"
                                        aria-live="polite"
                                        aria-label="Conversa"
                                        className="flex flex-col gap-2 text-sm"
                                    >
                                        {messages.map((turn, index) => (
                                            <p
                                                key={index}
                                                className={
                                                    turn.role === 'user'
                                                        ? 'max-w-[85%] self-end rounded-lg bg-navy px-3 py-2 text-white'
                                                        : 'max-w-[85%] self-start rounded-lg bg-sand px-3 py-2 text-ink-strong'
                                                }
                                            >
                                                <span className="sr-only">
                                                    {turn.role === 'user' ? 'Você: ' : 'Assistente: '}
                                                </span>
                                                {turn.content}
                                            </p>
                                        ))}
                                        {busy && <p className="self-start text-ink">Digitando…</p>}
                                        <div ref={logEndRef} />
                                    </div>
                                    <form
                                        onSubmit={(event) => {
                                            event.preventDefault();
                                            void ask();
                                        }}
                                        className="mt-3 flex gap-2"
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
                                        <button
                                            className="rounded bg-navy px-3 text-white disabled:opacity-50"
                                            disabled={busy}
                                        >
                                            Enviar
                                        </button>
                                    </form>
                                    <div className="mt-3 flex flex-wrap gap-3 text-sm">
                                        <button
                                            type="button"
                                            className="underline"
                                            onClick={() =>
                                                setChat((state) => transitionChat(state, { type: 'start-triage' }))
                                            }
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
                                        <>
                                            <SensitiveDataNotice id="chatbot-sensitive-data-notice" />
                                            <IntakeOptIn
                                                purpose="service_sensitive_data"
                                                checked={form.data.service_sensitive_data}
                                                onChange={(checked) => form.setData('service_sensitive_data', checked)}
                                            />
                                            <textarea
                                                aria-describedby="chatbot-sensitive-data-notice"
                                                ref={fieldRef as React.RefObject<HTMLTextAreaElement>}
                                                id="chatbot-step"
                                                required
                                                maxLength={5000}
                                                value={fieldValue}
                                                onChange={(event) => setFieldValue(event.target.value)}
                                                className="rounded border border-stone-300 px-3 py-2"
                                            />
                                        </>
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
                                    <p>Confira os dados que serão enviados à equipe do escritório.</p>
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
                                    <label className="grid gap-1">
                                        {chatbotOptionalPhone}
                                        <input
                                            type="tel"
                                            autoComplete="tel"
                                            maxLength={50}
                                            value={form.data.phone}
                                            onChange={(event) => form.setData('phone', event.target.value)}
                                            className="rounded border border-slate-500 px-2 py-1"
                                        />
                                    </label>
                                    <IntakeOptIn
                                        purpose="newsletter"
                                        checked={form.data.newsletter}
                                        onChange={(checked) => form.setData('newsletter', checked)}
                                    />
                                    <PrivacyAcknowledgment
                                        checked={form.data.privacy_acknowledged}
                                        onChange={(checked) => form.setData('privacy_acknowledged', checked)}
                                    />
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
