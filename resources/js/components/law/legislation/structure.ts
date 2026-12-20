/**
 * Defensive readers for the structured article JSON (`incisos_json`, `paragraphs_json`) stored by the
 * federal legislation sync (#216). Anything malformed is dropped instead of breaking the page.
 */

import { legislationText as text } from '../../../i18n/legislation';

interface Provision {
    text: string;
    redacao_dada_por: string | null;
    revoked: boolean;
}

export interface Alinea extends Provision {
    letter: string;
}

export interface Inciso extends Provision {
    number: string;
    alineas: Alinea[];
}

export interface Paragraph extends Provision {
    number: string;
    incisos: Inciso[];
}

type Raw = Record<string, unknown>;

function isRecord(value: unknown): value is Raw {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function str(value: unknown): string {
    return typeof value === 'string' ? value : '';
}

function provision(raw: Raw): Provision {
    const by = str(raw.redacao_dada_por).trim();
    return {
        text: str(raw.text),
        redacao_dada_por: by === '' ? null : by,
        revoked: raw.revoked === true,
    };
}

function records(value: unknown): Raw[] {
    return Array.isArray(value) ? value.filter(isRecord) : [];
}

export function parseAlineas(value: unknown): Alinea[] {
    return records(value).map((raw) => ({
        ...provision(raw),
        letter: str(raw.letter),
    }));
}

export function parseIncisos(value: unknown): Inciso[] {
    return records(value).map((raw) => ({
        ...provision(raw),
        number: str(raw.number),
        alineas: parseAlineas(raw.alineas),
    }));
}

export function parseParagraphs(value: unknown): Paragraph[] {
    return records(value).map((raw) => ({
        ...provision(raw),
        number: str(raw.number),
        incisos: parseIncisos(raw.incisos),
    }));
}

/** "Parágrafo único", "§ 2º" (ordinal up to 9, as printed by the Planalto) or "§ 10". */
export function paragraphLabel(number: string): string {
    const value = number.trim();
    if (/^[uú]nico$/i.test(value)) return text.show.soleParagraph;
    if (value.startsWith('§')) return value;
    if (/^\d+$/.test(value)) return Number(value) <= 9 ? `§ ${value}º` : `§ ${value}`;
    return `§ ${value}`;
}
