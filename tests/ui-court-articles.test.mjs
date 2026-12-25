// The article a screen names for a procedural deadline follows the court (#429): CLT in the Justiça do Trabalho,
// CPC in any other court, none while no court is known.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = (path, name) => bundle(`resources/js/${path}`, `ui-court-articles-${name}`, alias);
const { courtArticles } = await load('components/deadlines/courtArticles.ts', 'helper');
const { KindRadios } = await load('components/deadlines/DeadlineFields.tsx', 'radios');
const { kindOptions } = await load('components/deadlines/create/options.ts', 'options');
const { hearingStrings } = await load('i18n/hearings.ts', 'hearings');
const { filingText } = await load('i18n/filingPackages.ts', 'filing');
const { default: BackwardDialog } = await load('components/hearings/HearingDeadlineDialog.tsx', 'backward');
const { default: DerivedDialog } = await load('components/hearings/DerivedDeadlineDialog.tsx', 'derived');

const TRT_CASE = '0001234-56.2026.5.02.0311';
const TJ_CASE = '0001234-56.2026.8.26.0100';

await test('only the number of a court tells its branch of justice', () => {
    for (const labour of ['5.02', '5.00', '5.02/17', TRT_CASE, ' 5.15 ']) {
        assert.equal(courtArticles(labour).businessDays, 'Art. 775 CLT', labour);
        assert.equal(courtArticles(labour).recess, 'Art. 775-A CLT', labour);
    }
    for (const other of ['8.26', '4.03/1', '3.00', TJ_CASE]) {
        assert.equal(courtArticles(other).businessDays, 'Art. 219 CPC', other);
        assert.equal(courtArticles(other).recess, 'Art. 220 CPC', other);
    }
    for (const unknown of [null, undefined, '', '5', '5.0', '5.02/', 'Vara do Trabalho', 'TRT-2', '12345']) {
        assert.equal(courtArticles(unknown), null, String(unknown));
    }
});

async function radios(court) {
    installDom();
    const view = await mount(h(KindRadios, { kind: 'procedural', court, onChange: () => {} }));
    return view.container.textContent;
}

await test('the form option names the article of the chosen court, or none', async () => {
    assert.match(await radios('5.02'), /Processual \(dias úteis, Art\. 775 CLT\)/);
    assert.match(await radios('8.26'), /Processual \(dias úteis, Art\. 219 CPC\)/);
    const unknown = await radios(null);
    assert.match(unknown, /Processual \(dias úteis\)Processual penal \(dias corridos, Art\. 798 CPP\)Material/);
    assert.doesNotMatch(unknown, /CPC|CLT/);
});

await test('the hint of "Novo prazo" and the fixed texts follow the court', () => {
    const hint = (court) => kindOptions(court)[0].hint;
    assert.equal(hint('5.02'), 'Dias úteis (art. 775 CLT).');
    assert.equal(hint('8.26'), 'Dias úteis (art. 219 CPC).');
    assert.equal(hint(null), 'Dias úteis.');

    assert.equal(hearingStrings.derived.length(15, 'Art. 775 CLT'), '15 dias úteis (prazo processual, Art. 775 CLT)');
    assert.equal(hearingStrings.derived.length(15), '15 dias úteis (prazo processual)');
    assert.match(hearingStrings.backward.intro('Art. 775-A CLT'), /o recesso do Art\. 775-A CLT\./);
    assert.match(hearingStrings.backward.intro(), /o recesso de 20\/12 a 20\/01\./);
    assert.match(filingText.court.deadlineNote('Art. 775 CLT'), /prazos \(Art\. 775 CLT\); exibidas/);
    assert.match(filingText.court.deadlineNote(), /prazos; exibidas/);
});

async function dialog(element) {
    installDom();
    setPage({ url: '/erp/juridico/audiencias', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    globalThis.fetch = () => new Promise(() => {});
    await mount(element);
    return document.body.textContent;
}

const hearingDialog = (case_number) =>
    dialog(
        h(BackwardDialog, {
            hearing: { id: 1, legal_case_id: 9, date: '2027-02-01', case_number, responsible_user_id: null },
            rules: [{ code: 'r', title: 'Rol de testemunhas', length: 5, legal_basis: 'Art. 455 CPC', actor: 'Parte' }],
            members: [],
            onClose: () => {},
        }),
    );

const examinationDialog = (case_number) =>
    dialog(
        h(DerivedDialog, {
            examination: { id: 1, legal_case_id: 9, case_number, responsible_user_id: null },
            rules: [{ code: 'r', title: 'Quesitos', length: 15, legal_basis: 'Art. 465 §1º CPC', trigger_event: 'x' }],
            members: [],
            onClose: () => {},
        }),
    );

await test('the hearing and examination dialogs read the court of the case', async () => {
    assert.match(await hearingDialog(TRT_CASE), /recesso do Art\. 775-A CLT/);
    assert.match(await hearingDialog(TJ_CASE), /recesso do Art\. 220 CPC/);
    assert.match(await hearingDialog(null), /recesso de 20\/12 a 20\/01/);
    assert.match(await examinationDialog(TRT_CASE), /prazo processual, Art\. 775 CLT\)/);
    assert.match(await examinationDialog(TJ_CASE), /prazo processual, Art\. 219 CPC\)/);
    assert.match(await examinationDialog(null), /15 dias úteis \(prazo processual\)/);
});
