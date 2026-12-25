// WhatsApp inbox (#175): opt-in status and dialog, pt_BR template composer, media attachments.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CrmWhatsapp } = await bundle('resources/js/pages/Erp/Crm/Whatsapp.tsx', 'ui-whatsapp-page', alias);
const h = React.createElement;

const TEMPLATES = [
    {
        name: 'lembrete_audiencia',
        category: 'UTILITY',
        language: 'pt_BR',
        label: 'Lembrete de audiência',
        description: 'Aviso informativo de data, horário e modalidade de audiência.',
        body_preview:
            'Olá! Informamos que há audiência agendada para {{1}} ({{2}}). Nossa equipe permanece à disposição.',
        params: [
            { key: 'data_hora', label: 'Data e horário da audiência', placeholder: 'Ex.: 22/12/2026', max_length: 120 },
            { key: 'local', label: 'Modalidade ou orientação', placeholder: 'Ex.: videoconferência', max_length: 120 },
        ],
    },
];

const BASE_THREAD = {
    id: 7,
    contact_id: 3,
    display_name: 'Maria Lima',
    phone: '+55 11 99999-0000',
    window_open: false,
    window_expires_at: null,
    opted_in: true,
    opted_in_at: 1_766_000_000,
    opted_out: false,
    opted_out_at: null,
    needs_human_attention: false,
    last_message_at: 1_766_000_000,
};

function message(id, extra = {}) {
    return {
        id,
        direction: 'inbound',
        message_type: 'document',
        sender_kind: 'contact',
        sender_user_name: null,
        body: '',
        template_name: null,
        vault_document_id: null,
        media_mime_type: null,
        media_status: null,
        media_download_url: null,
        event_timestamp: 1_766_000_000,
        delivery_status: 'received',
        ...extra,
    };
}

function render(thread = {}, messages = [], templates = TEMPLATES) {
    installDom();
    setPage({ url: '/erp/crm/whatsapp/7', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    const active = { ...BASE_THREAD, ...thread };
    const props = {
        firm: { id: 1, name: 'Souza Advogados' },
        threads: [active],
        active_thread: active,
        messages,
        templates,
    };
    return mount(h(CrmWhatsapp, props));
}

const optInBadge = (container) => container.querySelector('[data-opt-in]');

/** The templates wait in a dialog of their own (#395). */
async function openComposer(view) {
    assert.equal(document.querySelector('[data-template-composer]'), null, 'closed until it is asked for');
    await act(() => view.container.querySelector('[data-template-open]').click());
    return document.querySelector('dialog[open] [data-template-composer]');
}

async function change(element, value) {
    // Set through the prototype setter so React's value tracker sees the change.
    const proto = Object.getPrototypeOf(element);
    await act(() => {
        Reflect.set(proto, element.type === 'checkbox' ? 'checked' : 'value', value, element);
        element.dispatchEvent(new window.Event(element.type === 'checkbox' ? 'click' : 'input', { bubbles: true }));
        if (element.tagName === 'SELECT') element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

await test('opt-in badge: registered, missing and opted-out states', async () => {
    let view = await render();
    assert.equal(optInBadge(view.container).textContent, 'Opt-in registrado');
    assert.equal(optInBadge(view.container).dataset.tone, 'success');
    assert.equal(view.container.querySelector('[data-opt-in-action]'), null, 'no action once opted in');

    view = await render({ opted_in: false, opted_in_at: null });
    assert.equal(optInBadge(view.container).textContent, 'Sem opt-in');
    assert.equal(optInBadge(view.container).dataset.tone, 'warning');
    assert.equal(view.container.querySelector('[data-opt-in-action]').textContent, 'Registrar opt-in');

    view = await render({ opted_out: true, opted_out_at: 1_766_100_000 });
    assert.equal(optInBadge(view.container).textContent, 'Pediu para não receber mais mensagens');
    assert.doesNotMatch(view.container.textContent, /Janela de 24h/);
    assert.equal(optInBadge(view.container).dataset.tone, 'danger');
    assert.equal(view.container.querySelector('[data-opt-in-action]').textContent, 'Reativar opt-in');
});

await test('opt-in dialog: regrant after opt-out requires confirmation and evidence', async () => {
    const view = await render({ opted_out: true, opted_out_at: 1_766_100_000 });
    await act(() => view.container.querySelector('[data-opt-in-action]').click());
    const form = document.querySelector('form[id^="whatsapp-opt-in-"]');
    assert.ok(form, 'dialog form rendered');
    assert.match(document.body.textContent, /LGPD, ADR 0057/);
    const submit = () => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));

    await submit();
    assert.match(form.textContent, /Confirme a reautorização/);
    await change(form.querySelector('input[type="checkbox"]'), true);
    await submit();
    assert.match(form.textContent, /Informe a evidência do novo consentimento/);
    assert.equal(globalThis.__INERTIA_CALLS__.length, 0, 'nothing posted without evidence');

    await change(form.querySelector('textarea'), '  Termo assinado em 18/12/2026  ');
    await submit();
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['post', '/erp/crm/whatsapp/7/opt-in', { evidence: 'Termo assinado em 18/12/2026', regrant: true }],
    ]);
});

await test('template composer: selector, labelled params with maxLength, live preview and POST', async () => {
    const view = await render();
    assert.equal(view.container.querySelector('textarea'), null, 'outside the 24h window only templates may be sent');
    const composer = await openComposer(view);
    await change(composer.querySelector('select'), 'lembrete_audiencia');
    const inputs = [...composer.querySelectorAll('input')];
    assert.equal(inputs.length, 2);
    assert.equal(inputs[0].getAttribute('maxlength'), '120');
    const label = composer.querySelector(`label[for="${inputs[0].id}"]`);
    assert.equal(label.textContent.replace('*', ''), 'Data e horário da audiência');

    const preview = () => composer.querySelector('[data-template-preview]');
    assert.match(preview().textContent, /\[Data e horário da audiência\]/);
    await change(inputs[0], '22/12/2026 às 10h00');
    await change(inputs[1], '<b>videoconferência</b>');
    assert.match(preview().textContent, /agendada para 22\/12\/2026 às 10h00 \(<b>videoconferência<\/b>\)/);
    assert.equal(preview().querySelector('b'), null, 'parameters are rendered as text, not HTML');

    await act(() =>
        composer.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        [
            'post',
            '/erp/crm/whatsapp/7/template',
            {
                template_name: 'lembrete_audiencia',
                language_code: 'pt_BR',
                params: ['22/12/2026 às 10h00', '<b>videoconferência</b>'],
            },
        ],
    ]);
    assert.equal(document.querySelector('dialog[open]'), null, 'a sent template closes the dialog');
});

await test('template composer: empty parameters are caught inline before posting', async () => {
    const composer = await openComposer(await render());
    await change(composer.querySelector('select'), 'lembrete_audiencia');
    await change(composer.querySelectorAll('input')[0], '22/12/2026');
    await act(() =>
        composer.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );
    const input = composer.querySelectorAll('input')[1];
    assert.equal(input.getAttribute('aria-invalid'), 'true');
    assert.match(
        document.getElementById(input.getAttribute('aria-describedby').split(' ')[0]).textContent,
        /Preencha o parâmetro "Modalidade ou orientação"/,
    );
    assert.equal(globalThis.__INERTIA_CALLS__.length, 0);
});

await test('template composer: errors without a field fall back to an inline alert', async () => {
    const composer = await openComposer(await render());
    await change(composer.querySelector('select'), 'lembrete_audiencia');
    await change(composer.querySelectorAll('input')[0], '22/12/2026');
    await change(composer.querySelectorAll('input')[1], 'presencial');
    globalThis.__INERTIA_ERRORS__ = {
        message: 'O envio de modelo fora da janela exige opt-in ativo e ausência de opt-out.',
    };
    await act(() =>
        composer.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );
    assert.match(composer.querySelector('[role="alert"]').textContent, /exige opt-in ativo/);
});

await test('template composer: without opt-in and after opt-out the reason takes the place of the button', async () => {
    let view = await render({ opted_in: false });
    assert.equal(view.container.querySelector('[data-template-open]'), null);
    assert.match(view.container.querySelector('[data-template-disabled]').textContent, /registre o opt-in/);

    view = await render({ opted_out: true });
    assert.equal(view.container.querySelector('[data-template-open]'), null);
    assert.equal(view.container.querySelector('textarea'), null, 'nor may a free answer be written');
    assert.match(view.container.querySelector('[data-template-disabled]').textContent, /solicitou opt-out/);
});

await test('reply: inside the 24h window a free answer is sent and the field is ready for the next', async () => {
    const view = await render({ window_open: true });
    const field = view.container.querySelector('textarea');
    await change(field, 'Podemos conversar amanhã às 10h?');
    await act(() => field.form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['post', '/erp/crm/whatsapp/7/reply', { body: 'Podemos conversar amanhã às 10h?' }],
    ]);
    assert.equal(field.value, '');
});

await test('media: stored attachment links to the Vault; rejected/failed show neutral badges', async () => {
    const messages = [
        message(1, {
            media_status: 'stored',
            media_mime_type: 'application/pdf',
            media_download_url: '/erp/crm/whatsapp/7/media/1',
            vault_document_id: 9,
        }),
        message(2, {
            media_status: 'stored',
            media_mime_type: 'image/jpeg',
            media_download_url: '/erp/crm/whatsapp/7/media/2',
        }),
        message(3, { media_status: 'rejected', media_mime_type: 'application/x-msdownload' }),
        message(4, { media_status: 'failed' }),
    ];
    const view = await render({ window_open: true }, messages);
    const links = [...view.container.querySelectorAll('[data-media="stored"] a')];
    assert.deepEqual(
        links.map((a) => a.getAttribute('href')),
        ['/erp/crm/whatsapp/7/media/1', '/erp/crm/whatsapp/7/media/2'],
    );
    assert.ok(links.every((a) => a.hasAttribute('download') && a.getAttribute('rel') === 'noopener noreferrer'));
    assert.match(links[0].textContent, /Baixar anexo no Cofre/);
    const kinds = [...view.container.querySelectorAll('[data-media="stored"]')].map((chip) => chip.textContent);
    assert.match(kinds[0], /^PDF/);
    assert.match(kinds[1], /^Imagem/);
    assert.equal(
        view.container.querySelector('[data-media="rejected"]').textContent,
        'Mídia rejeitada (formato/tamanho)',
    );
    assert.equal(view.container.querySelector('[data-media="failed"]').textContent, 'Falha ao baixar mídia');
    assert.doesNotMatch(view.container.textContent, /x-msdownload/, 'no technical details leak');
});

await test('WhatsApp sources use semantic tokens only (no slate-*) and no raw HTML', async () => {
    const files = [
        'resources/js/pages/Erp/Crm/Whatsapp.tsx',
        'resources/js/components/crm/WhatsappThread.tsx',
        'resources/js/components/crm/WhatsappOptIn.tsx',
        'resources/js/components/crm/WhatsappTemplateComposer.tsx',
        'resources/js/components/crm/WhatsappMedia.tsx',
        'resources/js/components/crm/WhatsappMessages.tsx',
        'resources/js/components/crm/WhatsappReply.tsx',
        'resources/js/components/crm/whatsapp-types.tsx',
    ];
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, /\bslate-\d/, file);
        assert.doesNotMatch(source, /dangerouslySetInnerHTML/, file);
    }
    const view = await render({}, [message(1, { media_status: 'failed' })]);
    assert.doesNotMatch(view.container.innerHTML, /\bslate-/);
});

await test('an empty inbox says that WhatsApp is not connected and links to the page for who may open it', async () => {
    const empty = async (props) => {
        installDom();
        setPage({ url: '/erp/crm/whatsapp', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
        return mount(
            h(CrmWhatsapp, {
                firm: { id: 1, name: 'Souza Advogados' },
                threads: [],
                active_thread: null,
                messages: [],
                templates: [],
                ...props,
            }),
        );
    };
    let view = await empty({ connected: false, can_configure: true });
    assert.match(view.container.textContent, /O WhatsApp não está conectado/);
    assert.ok(view.container.querySelector('a[href="/adm/whatsapp"]'));

    view = await empty({ connected: false, can_configure: false });
    assert.match(view.container.textContent, /Peça a quem administra o escritório/);
    assert.equal(view.container.querySelector('a[href="/adm/whatsapp"]'), null);

    view = await empty({ connected: true, can_configure: true });
    assert.doesNotMatch(view.container.textContent, /não está conectado/);
});

await test('a number that left its contact is told above the conversation', async () => {
    const left = await render({ number_left: true });
    assert.match(left.container.textContent, /Este número não é mais o de Maria Lima/);
    const same = await render({ number_left: false });
    assert.doesNotMatch(same.container.textContent, /não é mais o de/);
});
