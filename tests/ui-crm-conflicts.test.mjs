// The result of a check for conflicts of interest (#519): who, where, and what stays hidden.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { ConflictResults } = await bundle('resources/js/components/crm/ConflictResults.tsx', 'ui-crm-conflicts', alias);

const EMPTY = { case_id: null, title: null, number: null, contact_id: null, contact_name: null, record_id: null };
const hit = (group, source, name, extra = {}) => ({
    ...EMPTY,
    kind: 'exact_name',
    side: 'contact',
    source,
    name,
    group,
    cleared: false,
    ...extra,
});

async function show(hits, extra = {}) {
    installDom();
    setPage({});
    const report = {
        hits,
        snapshot: '',
        unresolved: true,
        similar_names_available: true,
        can_clear: true,
        message: null,
        ...extra,
    };
    const { container } = await mount(React.createElement(ConflictResults, { report }));
    return [...container.querySelectorAll('ul > li')].filter((item) => item.querySelector(':scope > p'));
}
const linksOf = (item) => [...item.querySelectorAll('a')].map((a) => [a.getAttribute('href'), a.textContent]);

await test('five cases of one person are one entry, and each row says which case it is', async () => {
    const cases = [1, 2, 3, 4, 5].map((id) =>
        hit(0, 'case_client', 'Marina Costa', { case_id: id, title: `Ação ${id}`, number: id === 1 ? '0001' : null }),
    );
    const people = await show([...cases, hit(1, 'case_opponent', 'Marina Costa', { case_id: 6, title: 'Despejo' })]);
    assert.equal(people.length, 2, 'the same name on the other side is another person');
    assert.equal(people[0].textContent.split('Marina Costa').length, 2, 'the name stands once');
    assert.deepEqual(linksOf(people[0]).slice(0, 2), [
        ['/erp/juridico/cases/1', 'Ação 1 · 0001'],
        ['/erp/juridico/cases/2', 'Ação 2'],
    ]);
    assert.equal(linksOf(people[0]).length, 5);
    assert.match(people[1].textContent, /Parte contrária no processo Despejo/);
    assert.match(people[1].textContent, /Nome igual ao do contato/);
});

await test('contacts, other matters and records of former clients say where they are', async () => {
    const people = await show([
        hit(0, 'client', 'Ana Lima', { contact_id: 4, side: 'opposing_party', kind: 'document' }),
        hit(1, 'lead_opponent', 'Beto Reis', { contact_id: 5, contact_name: 'Carla Dias' }),
        hit(2, 'former_client_record', 'Ex-cliente', { record_id: 7 }),
        hit(3, 'former_lead_record', 'Ex-lead'),
    ]);
    assert.deepEqual(linksOf(people[0]), [['/erp/crm/contacts/4', 'Abrir contato']]);
    assert.match(people[0].textContent, /CPF ou CNPJ igual ao da parte contrária/);
    assert.deepEqual(linksOf(people[1]), [['/erp/crm/contacts/5', 'Carla Dias']]);
    assert.deepEqual(linksOf(people[2]), [['/erp/crm/registros-de-conflito/7', 'Registro de conflito nº 7']]);
    assert.deepEqual(linksOf(people[3]), []);
});

await test('a restricted case says only that it exists', async () => {
    const restricted = { kind: null, side: null };
    const people = await show([
        hit(0, 'restricted_case', 'Possível conflito com processo restrito', restricted),
        hit(1, 'restricted_crm', 'Possível conflito com atendimento restrito', restricted),
    ]);
    assert.match(people[0].textContent, /Existe um processo que você não pode ver/);
    assert.match(people[1].textContent, /Existe um registro do atendimento que você não pode ver/);
    assert.equal(people.flatMap(linksOf).length, 0);
    assert.doesNotMatch(people[0].textContent, /null|undefined|ao do contato/);
});

await test('a check that did not end is never "no conflict"', async () => {
    await show([], { message: 'Verificação de conflitos não concluída.', can_clear: false });
    assert.match(document.body.textContent, /não concluída/);
    assert.doesNotMatch(document.body.textContent, /Nenhum possível conflito/);
});

await test('a win that was refused sends the person who may see the case to the check', async () => {
    const people = await show([hit(0, 'withheld_case', 'Possível conflito com processo sigiloso', { kind: null })]);
    assert.match(people[0].textContent, /Use “Verificar conflitos”/);
    assert.doesNotMatch(people[0].textContent, /não pode ver/);
});

await test('a restricted row that was cleared asks for nothing', async () => {
    const people = await show([hit(0, 'restricted_case', 'Processo restrito', { kind: null, cleared: true })]);
    assert.match(people[0].textContent, /Liberado com justificativa/);
    assert.doesNotMatch(people[0].textContent, /Peça a um administrador/);
});

await test('a record without a name has a heading', async () => {
    const people = await show([hit(0, 'former_lead_record', '')]);
    assert.equal(people[0].querySelector('p').textContent, 'Registro de conflito');
});

await test('only who may clear the matches is told to clear them', async () => {
    await show([hit(0, 'client', 'Ana Lima')], { can_clear: false });
    assert.match(document.body.textContent, /Peça a um administrador ou ao advogado responsável/);
    await show([hit(0, 'client', 'Ana Lima')]);
    assert.doesNotMatch(document.body.textContent, /Peça a um administrador/);
});

await test('what was not compared stands beside "no match"', async () => {
    await show([], { unresolved: false, can_clear: false, unreadable_record: true, unnamed_party: true });
    assert.match(document.body.textContent, /não pôde ser lido/);
    assert.match(document.body.textContent, /não traz um nome que possa ser comparado/);
    assert.match(document.body.textContent, /Nenhum possível conflito no que foi comparado/);
    assert.doesNotMatch(document.body.textContent, /conflito encontrado/);
});

await test('a win refused for a record that nobody could read says what to do', async () => {
    const message = 'Um registro do escritório não pôde ser lido. Avise o suporte.';
    await show([], { unresolved: false, can_clear: false, unreadable_record: true, message });
    assert.match(document.body.textContent, /Avise o suporte/);
    assert.match(document.body.textContent, /não pode ser marcada como ganha/);
    await show([hit(0, 'client', 'Ana Lima', { cleared: true })], { unresolved: false, unreadable_record: true });
    assert.doesNotMatch(document.body.textContent, /pode ser movida para Ganho/);
});

await test('a frequent party is named with its count, and a row offers the mark only when the server does', async () => {
    const rows = [
        hit(0, 'case_opponent', 'Banco Aurora; Ana', { case_id: 1, title: 'Cobrança', markable: ['Ana'] }),
        hit(1, 'case_opponent', 'Outra Parte', { case_id: 2, title: 'Despejo', markable: [] }),
    ];
    installDom();
    setPage({});
    const report = {
        hits: rows,
        snapshot: '',
        unresolved: true,
        similar_names_available: true,
        can_clear: true,
        message: null,
        frequent: [{ name: 'Banco Aurora', cases: 12 }],
    };
    const offered = [];
    const rowAction = (names) => {
        offered.push(names);
        return React.createElement('button', { type: 'button' }, 'Não avisar mais sobre esta parte');
    };
    const { container } = await mount(React.createElement(ConflictResults, { report, rowAction }));
    assert.match(container.textContent, /Banco Aurora é parte contrária frequente: 12 processos não geram aviso\./);
    assert.equal(container.querySelectorAll('button').length, 1);
    assert.deepEqual(offered.at(-1), ['Ana']);
});

await test('one case and no case have their own words', async () => {
    await show([], { unresolved: false, frequent: [{ name: 'Banco Aurora', cases: 1 }] });
    assert.match(document.body.textContent, /: 1 processo não gera aviso\./);
    await show([], { unresolved: false, frequent: [{ name: 'Banco Aurora', cases: 0 }] });
    assert.match(document.body.textContent, /: processos contra essa parte não geram aviso\./);
});
