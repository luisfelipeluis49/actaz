// Every code the server writes in a case history or in a personal data request history has a Portuguese label (#519).
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';

const { activityLabels, activityLabel } = await bundle('resources/js/i18n/cases.ts', 'history-labels-cases');
const { lgpdText, lgpdEventLabel } = await bundle('resources/js/i18n/lgpd.ts', 'history-labels-lgpd');

const sources = readdirSync('src', { recursive: true })
    .filter((path) => path.endsWith('.rs'))
    .map((path) => ({ path, text: readFileSync(join('src', path), 'utf8') }));

/** The argument text of every call of `name(...)`. */
function callArguments(text, name) {
    const found = [];
    for (const match of text.matchAll(new RegExp(`(?<!fn )\\b${name}\\(`, 'g'))) {
        let end = match.index + match[0].length;
        for (let depth = 1; depth > 0 && end < text.length; end += 1) {
            depth += text[end] === '(' ? 1 : text[end] === ')' ? -1 : 0;
        }
        found.push(text.slice(match.index + match[0].length, end - 1));
    }
    return found;
}

const literals = (text, pattern) => [...text.matchAll(pattern)].map((match) => match[1]);
// Case codes reach `record_activity` through constants and variables too, so their prefixes are read everywhere.
const CASE_PREFIXES = /"((?:legal_case\.|document_requirement\.|lgpd\.erasure_|process_monitor\.sealed_)[a-z_]+)"/g;
const CODE = /"([a-z_]+\.[a-z_]+)"/g;
const CASE_SUBJECT = /"LegalCase"|\bCASE_SUBJECT_TYPE\b/;

function caseCodes() {
    const codes = new Set();
    for (const { path, text } of sources) {
        literals(text, CASE_PREFIXES).forEach((code) => codes.add(code));
        const inCaseModule = path.includes(join('law', 'cases'));
        callArguments(text, 'record_activity')
            .filter((call) => CASE_SUBJECT.test(call) || (inCaseModule && /\bSUBJECT_TYPE\b/.test(call)))
            .forEach((call) => literals(call, CODE).forEach((code) => codes.add(code)));
    }
    return [...codes];
}

/** The event type is the sixth argument of `record_event_in` and the third of its wrapper in `correction.rs`. */
function requestEventCodes() {
    const codes = new Set();
    for (const { text } of sources) {
        for (const [name, position] of [
            ['record_event_in', 5],
            ['record_staff_event_in', 2],
        ]) {
            for (const call of callArguments(text, name)) {
                const literal = /^"([a-z_]+)"$/.exec(call.split(',')[position]?.trim() ?? '');
                if (literal) codes.add(literal[1]);
            }
        }
    }
    return [...codes];
}

void test('every case history code has a label', () => {
    const codes = caseCodes();
    assert.ok(codes.includes('document_requirement.created'), 'the scan found the codes');
    assert.ok(codes.includes('lgpd.erasure_fulfilled'), 'the scan found the codes kept in a variable');
    assert.deepEqual(
        codes.filter((code) => !activityLabels[code]),
        [],
    );
});

void test('every personal data request event has a label', () => {
    const codes = requestEventCodes();
    assert.ok(codes.includes('export_ready'), 'the scan found the codes');
    assert.ok(codes.includes('consent_revoked'), 'the scan found the codes passed through the wrapper');
    assert.deepEqual(
        codes.filter((code) => !lgpdText.events[code]),
        [],
    );
});

void test('a code without a label is never shown raw', () => {
    assert.equal(activityLabel('legal_case.something_new'), 'Outro registro do sistema');
    assert.equal(lgpdEventLabel('something_new'), 'Outro registro da solicitação');
});
