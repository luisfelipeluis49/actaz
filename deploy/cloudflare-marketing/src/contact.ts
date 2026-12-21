// Demo request form for actaz.com.br (#383). Mirrors `MarketingContactForm` in
// src/http/handlers/marketing/contact.rs; keep the rules and messages in sync.

export const CONSENT_TEXT_VERSION = 'marketing-demo-2026-12';
export const THANK_YOU = 'Recebemos seu pedido de demonstração. Nossa equipe responderá pelo e-mail informado.';
const TEAM_SIZES = ['1', '2-5', '6-20', '21+'];
const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export type ContactInput = Record<string, unknown>;
export type ContactErrors = Record<string, string>;

export type Inquiry = {
    name: string;
    email: string;
    firm: string | null;
    phone: string | null;
    teamSize: string | null;
    message: string;
};

function text(input: ContactInput, field: string): string {
    const value = input[field];
    return typeof value === 'string' ? value.trim() : '';
}

function length(value: string): number {
    // Code points, like Rust chars().count() in the app validator.
    return Array.from(value).length;
}

function lengthError(value: string, min: number, max: number): string | null {
    if (length(value) < min) return `Informe pelo menos ${min} caracteres.`;
    if (length(value) > max) return `Use no máximo ${max} caracteres.`;
    return null;
}

function requiredText(value: string, missing: string, min: number, max: number): string | null {
    return value === '' ? missing : lengthError(value, min, max);
}

function messageError(value: string): string | null {
    if (value === '') return 'Conte brevemente como podemos ajudar.';
    if (length(value) < 10) return 'Escreva pelo menos 10 caracteres.';
    return length(value) > 2000 ? 'Use no máximo 2000 caracteres.' : null;
}

function emailError(value: string): string | null {
    if (value === '') return 'Informe seu e-mail.';
    if (!EMAIL.test(value)) return 'Informe um e-mail válido.';
    return length(value) > 160 ? 'Use no máximo 160 caracteres.' : null;
}

function consented(value: unknown): boolean {
    return value === true || value === 1 || value === '1' || value === 'true' || value === 'on' || value === 'yes';
}

function fieldErrors(input: ContactInput): Record<string, string | null> {
    const teamSize = text(input, 'team_size');
    return {
        name: requiredText(text(input, 'name'), 'Informe seu nome.', 2, 120),
        email: emailError(text(input, 'email')),
        firm: lengthError(text(input, 'firm'), 0, 160),
        phone: lengthError(text(input, 'phone'), 0, 40),
        team_size: teamSize === '' || TEAM_SIZES.includes(teamSize) ? null : 'Selecione um tamanho de equipe válido.',
        message: messageError(text(input, 'message')),
        lgpd_consent: consented(input.lgpd_consent) ? null : 'Confirme a autorização LGPD para enviar o pedido.',
        consent_text_version:
            text(input, 'consent_text_version') === CONSENT_TEXT_VERSION
                ? null
                : 'Versão do termo de consentimento inválida.',
    };
}

/** Field errors keyed like the Rust validator, empty when the input is valid. */
export function validate(input: ContactInput): ContactErrors {
    const errors: ContactErrors = {};
    for (const [field, error] of Object.entries(fieldErrors(input))) if (error) errors[field] = error;
    return errors;
}

/** Honeypot: real visitors never see or fill `website`. */
export function isBot(input: ContactInput): boolean {
    return text(input, 'website') !== '';
}

function optional(input: ContactInput, field: string): string | null {
    return text(input, field) || null;
}

export function inquiryFrom(input: ContactInput): Inquiry {
    return {
        name: text(input, 'name'),
        email: text(input, 'email'),
        firm: optional(input, 'firm'),
        phone: optional(input, 'phone'),
        teamSize: optional(input, 'team_size'),
        message: text(input, 'message'),
    };
}
