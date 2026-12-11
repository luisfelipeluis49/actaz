--
-- PostgreSQL database dump
--



SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: pg_trgm; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;


--
-- Name: unaccent; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS unaccent WITH SCHEMA public;


--
-- Name: vector; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;


--
-- Name: agent_plan_revisions_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.agent_plan_revisions_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'UPDATE'
                   AND (coalesce(current_setting('actaz.agent_key_rotation', true), '') = 'on'
                        OR coalesce(current_setting('actaz.erasure', true), '') = 'on')
                   AND (to_jsonb(NEW) - 'before_plan_encrypted' - 'after_plan_encrypted')
                       = (to_jsonb(OLD) - 'before_plan_encrypted' - 'after_plan_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'agent plan revisions are append-only';
            END;
        $$;


--
-- Name: agent_tool_call_cases_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.agent_tool_call_cases_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE'
                   AND coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                    RETURN OLD;
                END IF;
                RAISE EXCEPTION 'agent tool call cases are append-only';
            END;
        $$;


--
-- Name: agent_tool_calls_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.agent_tool_calls_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'UPDATE'
                   AND (coalesce(current_setting('actaz.agent_key_rotation', true), '') = 'on'
                        OR coalesce(current_setting('actaz.erasure', true), '') = 'on')
                   AND (to_jsonb(NEW) - 'result_encrypted') = (to_jsonb(OLD) - 'result_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'agent tool calls are append-only';
            END;
        $$;


--
-- Name: ai_usage_events_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.ai_usage_events_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE'
                   AND coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                    RETURN OLD;
                END IF;
                RAISE EXCEPTION 'ai usage events are append-only';
            END;
        $$;


--
-- Name: assert_case_expense_client_fund_statement(bigint, bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.assert_case_expense_client_fund_statement(p_firm_id bigint, p_expense_id bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
            DECLARE reserved_statement_id BIGINT; active_count BIGINT; active_statement_id BIGINT;
            BEGIN
                SELECT client_fund_statement_id INTO reserved_statement_id FROM case_expenses WHERE firm_id=p_firm_id AND id=p_expense_id;
                IF NOT FOUND THEN RETURN; END IF;
                SELECT count(*),min(se.statement_id) INTO active_count,active_statement_id
                    FROM client_fund_statement_expenses se JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
                    WHERE se.firm_id=p_firm_id AND se.expense_id=p_expense_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id);
                IF (reserved_statement_id IS NULL AND active_count<>0)
                   OR (reserved_statement_id IS NOT NULL AND (active_count<>1 OR active_statement_id IS DISTINCT FROM reserved_statement_id)) THEN
                    RAISE EXCEPTION 'client fund statement expense reservation and allocation must agree';
                END IF;
            END $$;


--
-- Name: assert_case_expense_invoice_reservation(bigint, bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.assert_case_expense_invoice_reservation(p_firm_id bigint, p_expense_id bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
            DECLARE reserved_invoice_id BIGINT; live_line_count BIGINT; live_invoice_id BIGINT;
            BEGIN
                SELECT invoice_id INTO reserved_invoice_id FROM case_expenses WHERE firm_id=p_firm_id AND id=p_expense_id;
                IF NOT FOUND THEN RETURN; END IF;
                SELECT count(*),min(ii.invoice_id) INTO live_line_count,live_invoice_id
                    FROM invoice_items ii JOIN invoices i ON i.firm_id=ii.firm_id AND i.id=ii.invoice_id
                    WHERE ii.firm_id=p_firm_id AND ii.case_expense_id=p_expense_id
                      AND ii.kind='despesa' AND i.status IN ('rascunho','emitida');
                IF (reserved_invoice_id IS NULL AND live_line_count<>0)
                   OR (reserved_invoice_id IS NOT NULL AND (live_line_count<>1 OR live_invoice_id IS DISTINCT FROM reserved_invoice_id)) THEN
                    RAISE EXCEPTION 'invoice expense reservation and live line must agree';
                END IF;
            END; $$;


--
-- Name: bank_reconciliation_block_matched_reversal(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.bank_reconciliation_block_matched_reversal() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    PERFORM 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR UPDATE;
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL AND EXISTS (
                    SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = NEW.firm_id
                    AND entry_id = NEW.reverses_entry_id AND unmatched_at IS NULL
                ) THEN RAISE EXCEPTION 'unmatch the bank statement line before reversing this entry'; END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: bank_reconciliation_match_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.bank_reconciliation_match_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE line bank_statement_lines%ROWTYPE; entry finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'reconciliation matches are append-only'; END IF;
                IF TG_OP = 'UPDATE' THEN
                    IF OLD.unmatched_at IS NOT NULL OR NEW.unmatched_at IS NULL OR NEW.unmatched_by IS NULL
                       OR NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.account_id IS DISTINCT FROM OLD.account_id
                       OR NEW.line_id IS DISTINCT FROM OLD.line_id OR NEW.entry_id IS DISTINCT FROM OLD.entry_id
                       OR NEW.matched_by IS DISTINCT FROM OLD.matched_by OR NEW.matched_at IS DISTINCT FROM OLD.matched_at THEN
                        RAISE EXCEPTION 'only one unmatch transition is allowed';
                    END IF;
                    UPDATE bank_statement_lines SET status = 'pendente' WHERE firm_id = OLD.firm_id AND id = OLD.line_id;
                    RETURN NEW;
                END IF;
                SELECT * INTO line FROM bank_statement_lines WHERE firm_id = NEW.firm_id AND id = NEW.line_id;
                SELECT * INTO entry FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.entry_id;
                IF line.id IS NULL OR entry.id IS NULL OR line.account_id <> NEW.account_id
                   OR entry.account_id <> NEW.account_id OR line.amount_cents = 0
                   OR abs(line.amount_cents) <> entry.amount_cents
                   OR (line.amount_cents > 0) <> (entry.direction = 'entrada')
                   OR line.status <> 'pendente'
                   OR EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = entry.firm_id AND r.reverses_entry_id = entry.id)
                   OR entry.reverses_entry_id IS NOT NULL THEN
                    RAISE EXCEPTION 'reconciliation match must have the same account, direction and amount and an unreversed entry';
                END IF;
                UPDATE bank_statement_lines SET status = 'conciliado' WHERE firm_id = NEW.firm_id AND id = NEW.line_id;
                RETURN NEW;
            END;
        $$;


--
-- Name: bank_statement_import_account_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.bank_statement_import_account_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM finance_accounts WHERE firm_id = NEW.firm_id AND id = NEW.account_id AND active) THEN
                    RAISE EXCEPTION 'bank statement import requires an active account';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: bank_statement_line_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.bank_statement_line_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'bank statement lines are retained'; END IF;
                IF TG_OP = 'UPDATE' AND (
                    NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.import_id IS DISTINCT FROM OLD.import_id
                    OR NEW.account_id IS DISTINCT FROM OLD.account_id OR NEW.posted_on IS DISTINCT FROM OLD.posted_on
                    OR NEW.amount_cents IS DISTINCT FROM OLD.amount_cents OR NEW.bank_txn_id IS DISTINCT FROM OLD.bank_txn_id
                    OR NEW.created_at IS DISTINCT FROM OLD.created_at
                ) THEN RAISE EXCEPTION 'bank statement lines are immutable'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.memo_encrypted IS DISTINCT FROM OLD.memo_encrypted
                    AND current_setting('actaz.bank_statement_memo_rotation', true) IS DISTINCT FROM 'on' THEN
                    RAISE EXCEPTION 'bank statement memos are immutable outside key rotation';
                END IF;
                IF TG_OP = 'INSERT' AND (NEW.status <> 'pendente' OR NEW.ignored_reason IS NOT NULL OR NOT EXISTS (
                    SELECT 1 FROM finance_accounts a JOIN bank_statement_imports i
                    ON i.firm_id = a.firm_id AND i.account_id = a.id
                    WHERE a.firm_id = NEW.firm_id AND a.id = NEW.account_id AND a.active AND i.id = NEW.import_id
                )) THEN RAISE EXCEPTION 'bank statement import requires an active account and pending lines'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.status IS DISTINCT FROM OLD.status AND NOT (
                    (OLD.status = 'pendente' AND NEW.status IN ('ignorado', 'conciliado'))
                    OR (OLD.status = 'ignorado' AND NEW.status = 'pendente')
                    OR (OLD.status = 'conciliado' AND NEW.status = 'pendente'
                        AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches
                            WHERE firm_id = OLD.firm_id AND line_id = OLD.id AND unmatched_at IS NULL))
                ) THEN RAISE EXCEPTION 'invalid bank statement line status transition'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.status = 'conciliado' AND NOT EXISTS (
                    SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = NEW.firm_id
                    AND line_id = NEW.id AND unmatched_at IS NULL
                ) THEN RAISE EXCEPTION 'a line can be reconciled only by an active match'; END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_expense_opponent_reimbursements_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_opponent_reimbursements_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'opposing-party reimbursement records are immutable'; END;
        $$;


--
-- Name: case_expense_outstanding_cents(bigint, bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_outstanding_cents(p_firm_id bigint, p_expense_id bigint) RETURNS bigint
    LANGUAGE sql STABLE
    AS $$
            SELECT COALESCE((
                SELECT CASE WHEN l.title_id IS NOT NULL THEN
                    CASE WHEN t.status IN ('aberto','parcial') THEN GREATEST(l.allocation_cents-COALESCE((
                        SELECT sum(a.amount_cents) FROM case_expense_settlement_allocations a
                        JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                        WHERE a.firm_id=e.firm_id AND a.title_id=l.title_id AND a.expense_id=e.id AND s.reversed_by_entry_id IS NULL
                    ),0),0) ELSE 0 END
                ELSE GREATEST(e.amount_cents-COALESCE((
                    SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                    WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                      AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)
                ),0),0) END
                FROM case_expenses e
                LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
                LEFT JOIN finance_titles t ON t.firm_id=l.firm_id AND t.id=l.title_id
                WHERE e.firm_id=p_firm_id AND e.id=p_expense_id
            ),0)::bigint
        $$;


--
-- Name: case_expense_payment_links_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_payment_links_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'expense payment links are immutable'; END;
        $$;


--
-- Name: case_expense_receipts_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_receipts_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         DECLARE current_status TEXT; paid_on_value DATE; retention_until DATE; contact BIGINT; receipt_anchor DATE;
         BEGIN
             IF TG_OP='DELETE' THEN
                 SELECT e.status,e.paid_on,lc.contact_id INTO current_status,paid_on_value,contact
                   FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                   WHERE e.firm_id=OLD.firm_id AND e.id=OLD.expense_id;
                 SELECT GREATEST((OLD.created_at AT TIME ZONE 'America/Sao_Paulo')::date,
                     paid_on_value,(SELECT max(received_on) FROM case_expense_opponent_reimbursements WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id),
                     (SELECT max(s.paid_on) FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id WHERE a.firm_id=OLD.firm_id AND a.expense_id=OLD.expense_id),
                     (SELECT max(i.issued_on) FROM case_expenses e JOIN invoices i ON i.firm_id=e.firm_id AND i.id=e.invoice_id WHERE e.firm_id=OLD.firm_id AND e.id=OLD.expense_id)) INTO receipt_anchor;
                 retention_until := finance_document_retention_until(OLD.firm_id,contact,receipt_anchor);
                 IF (SELECT finance_tax_proceeding_open FROM firms WHERE id=OLD.firm_id FOR SHARE) IS TRUE
                    OR retention_until IS NULL OR (now() AT TIME ZONE 'America/Sao_Paulo')::date < retention_until THEN
                     RAISE EXCEPTION 'receipt is protected by its retention period';
                 END IF;
                 RETURN OLD;
             END IF;
             IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                AND (to_jsonb(NEW) - 'original_name_encrypted' - 'data_key_encrypted') =
                    (to_jsonb(OLD) - 'original_name_encrypted' - 'data_key_encrypted') THEN RETURN NEW; END IF;
             RAISE EXCEPTION 'expense receipt metadata is immutable';
         END; $$;


--
-- Name: case_expense_receipts_no_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_receipts_no_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'case expense receipts cannot be truncated'; END;
        $$;


--
-- Name: case_expense_settlement_allocations_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_settlement_allocations_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'expense settlement allocations are immutable'; END;
        $$;


--
-- Name: case_expense_title_links_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expense_title_links_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE' OR current_setting('actaz.case_expense_title_link', true) IS DISTINCT FROM 'on'
                   OR NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.expense_id IS DISTINCT FROM OLD.expense_id
                   OR NEW.title_id IS DISTINCT FROM OLD.title_id OR NEW.allocation_cents IS DISTINCT FROM OLD.allocation_cents
                   OR (OLD.active IS FALSE AND NEW.active IS DISTINCT FROM OLD.active) THEN
                    RAISE EXCEPTION 'expense title allocations are immutable';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_expenses_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expenses_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'case expenses cannot be deleted'; END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'description_encrypted' - 'supplier_encrypted' - 'cancellation_reason_encrypted' - 'updated_at') =
                       (to_jsonb(OLD) - 'description_encrypted' - 'supplier_encrypted' - 'cancellation_reason_encrypted' - 'updated_at') THEN
                    RETURN NEW;
                END IF;
                IF current_setting('actaz.case_expense_invoice',true)='on'
                   AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id
                   AND (to_jsonb(NEW) - 'invoice_id')=(to_jsonb(OLD) - 'invoice_id') THEN
                    IF OLD.invoice_id IS NOT NULL AND NEW.invoice_id IS NOT NULL THEN
                        RAISE EXCEPTION 'invoice expense reservations cannot move between invoices';
                    END IF;
                    IF NEW.invoice_id IS NOT NULL AND NOT EXISTS (
                        SELECT 1 FROM invoices i JOIN case_expenses e ON e.firm_id=i.firm_id
                        JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                        WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id AND i.status='rascunho'
                          AND e.id=NEW.id AND lc.contact_id=i.client_contact_id
                          AND e.status='registrada' AND e.reimbursable AND e.funding_state='adiantada_escritorio_pendente'
                          AND EXISTS (SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                          AND NOT EXISTS (SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)) THEN
                        RAISE EXCEPTION 'invoice expense reservation requires an eligible reimbursable expense';
                    END IF;
                    IF NEW.invoice_id IS NULL AND OLD.invoice_id IS NOT NULL AND
                       NOT EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id
                           AND (i.status='rascunho' OR (i.status='cancelada' AND current_setting('actaz.invoice_cancel',true)='on'))) THEN
                        RAISE EXCEPTION 'invoice expense reservation can only be released from a draft or canceled invoice';
                    END IF;
                    RETURN NEW;
                END IF;
                IF OLD.invoice_id IS NOT NULL THEN
                    IF current_setting('actaz.case_expense_state',true)='on'
                       AND (to_jsonb(NEW) - 'status' - 'funding_state' - 'updated_at')=(to_jsonb(OLD) - 'status' - 'funding_state' - 'updated_at') THEN
                        RETURN NEW;
                    END IF;
                    RAISE EXCEPTION 'invoice-reserved expenses cannot be changed';
                END IF;
                IF current_setting('actaz.case_expense_state', true) IS DISTINCT FROM 'on'
                   AND (OLD.status <> 'registrada' OR NEW.status IS DISTINCT FROM OLD.status
                        OR NEW.funding_state IS DISTINCT FROM OLD.funding_state) THEN
                    RAISE EXCEPTION 'case expense state changes require the expense service';
                END IF;
                IF NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id
                   OR NEW.created_by IS DISTINCT FROM OLD.created_by OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
                    RAISE EXCEPTION 'case expense ownership is immutable';
                END IF;
                IF OLD.invoice_id IS NOT NULL AND NEW.invoice_id IS NOT NULL AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id THEN
                    RAISE EXCEPTION 'an invoice-reserved expense cannot move to another invoice';
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: case_expenses_no_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_expenses_no_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'case expenses cannot be truncated'; END;
        $$;


--
-- Name: case_fee_agreement_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_agreement_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'contract_reference_encrypted'-'retention_clause_encrypted') =
                       (to_jsonb(OLD)-'contract_reference_encrypted'-'retention_clause_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'case fee agreements are append only';
            END;
        $$;


--
-- Name: case_fee_cancel_history_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_cancel_history_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.stage='cancelado' AND OLD.stage IS DISTINCT FROM 'cancelado'
                   AND EXISTS (SELECT 1 FROM case_fee_event_transitions WHERE firm_id=OLD.firm_id AND event_id=OLD.id AND to_stage='receita_realizada') THEN
                    RAISE EXCEPTION 'realized case fee events cannot be cancelled';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_fee_destaque_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_destaque_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'destaque requests are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'lifting_reference_encrypted')=(to_jsonb(OLD)-'lifting_reference_encrypted') THEN RETURN NEW; END IF;
                IF NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id
                   OR NEW.agreement_id IS DISTINCT FROM OLD.agreement_id THEN RAISE EXCEPTION 'destaque request identity is immutable'; END IF;
                IF NEW.status IS DISTINCT FROM OLD.status AND NOT ((OLD.status='rascunho' AND NEW.status='pronto_para_protocolo')
                    OR (OLD.status='pronto_para_protocolo' AND NEW.status='protocolado')) THEN
                    RAISE EXCEPTION 'invalid destaque request transition';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_fee_distribution_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_distribution_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'case fee distributions are append only'; END; $$;


--
-- Name: case_fee_event_title_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_event_title_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'case fee event titles are append only'; END; $$;


--
-- Name: case_fee_event_transition_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_event_transition_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'case fee events are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted'-'cancel_reason_encrypted') =
                       (to_jsonb(OLD)-'evidence_reference_encrypted'-'cancel_reason_encrypted') THEN RETURN NEW; END IF;
                IF NEW.stage IS DISTINCT FROM OLD.stage AND NOT (
                    (OLD.stage='previsao_condicional' AND NEW.stage IN ('a_receber','cancelado')) OR
                    (OLD.stage='a_receber' AND NEW.stage='cancelado') OR
                    (OLD.stage='a_receber' AND NEW.stage='receita_realizada' AND current_setting('actaz.case_fee_lifecycle_sync',true)='on') OR
                    (OLD.stage='receita_realizada' AND NEW.stage='a_receber' AND current_setting('actaz.case_fee_lifecycle_sync',true)='on')
                ) THEN RAISE EXCEPTION 'invalid case fee event transition'; END IF;
                IF NEW.event_kind IS DISTINCT FROM OLD.event_kind OR NEW.amount_cents IS DISTINCT FROM OLD.amount_cents
                   OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.firm_id IS DISTINCT FROM OLD.firm_id THEN
                    RAISE EXCEPTION 'case fee event facts are immutable';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_fee_reciprocal_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_reciprocal_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'reciprocal fee obligations are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted')=(to_jsonb(OLD)-'evidence_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'reciprocal fee obligations are immutable';
            END;
        $$;


--
-- Name: case_fee_split_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_split_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'signed_reference_encrypted') = (to_jsonb(OLD)-'signed_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'sucumbencia split agreements are append only';
            END;
        $$;


--
-- Name: case_fee_title_cancel_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_title_cancel_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.status='cancelado' AND OLD.status IS DISTINCT FROM 'cancelado'
                   AND EXISTS (SELECT 1 FROM case_fee_event_titles WHERE firm_id=OLD.firm_id AND finance_title_id=OLD.id)
                   AND COALESCE(current_setting('actaz.case_fee_title_cancel',true),'') <> 'on' THEN
                    RAISE EXCEPTION 'Use o cancelamento do evento de honorários';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: case_fee_transition_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.case_fee_transition_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'case fee event transitions are append only'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted')=(to_jsonb(OLD)-'evidence_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'case fee event transitions are append only';
            END;
        $$;


--
-- Name: check_case_expense_client_fund_from_expense(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_case_expense_client_fund_from_expense() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                PERFORM assert_case_expense_client_fund_statement(NEW.firm_id,NEW.id);
                RETURN NULL;
            END $$;


--
-- Name: check_case_expense_client_fund_from_statement_expense(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_case_expense_client_fund_from_statement_expense() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                PERFORM assert_case_expense_client_fund_statement(NEW.firm_id,NEW.expense_id);
                RETURN NULL;
            END $$;


--
-- Name: check_case_expense_reservation_from_expense(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_case_expense_reservation_from_expense() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                PERFORM assert_case_expense_invoice_reservation(NEW.firm_id,NEW.id);
                RETURN NULL;
            END; $$;


--
-- Name: check_case_expense_reservation_from_item(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_case_expense_reservation_from_item() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='DELETE' THEN
                    IF OLD.case_expense_id IS NOT NULL THEN
                        PERFORM assert_case_expense_invoice_reservation(OLD.firm_id,OLD.case_expense_id);
                    END IF;
                    RETURN NULL;
                END IF;
                IF TG_OP='UPDATE' AND OLD.case_expense_id IS NOT NULL THEN
                    PERFORM assert_case_expense_invoice_reservation(OLD.firm_id,OLD.case_expense_id);
                END IF;
                IF NEW.case_expense_id IS NOT NULL AND (TG_OP='INSERT' OR NEW.case_expense_id IS DISTINCT FROM OLD.case_expense_id OR NEW.invoice_id IS DISTINCT FROM OLD.invoice_id) THEN
                    PERFORM assert_case_expense_invoice_reservation(NEW.firm_id,NEW.case_expense_id);
                END IF;
                RETURN NULL;
            END; $$;


--
-- Name: check_membership_supervision(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_membership_supervision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            SELECT name INTO NEW.profile_name FROM profiles WHERE id = NEW.profile_id;
            IF TG_OP = 'UPDATE' AND NEW.profile_id <> OLD.profile_id
                AND NEW.profile_name <> 'SupervisedLawyer' THEN
                NEW.supervision_kind := NULL;
                NEW.supervisor_membership_id := NULL;
            END IF;
            IF NEW.supervisor_membership_id IS NOT NULL THEN
                PERFORM 1 FROM firm_user
                WHERE firm_id = NEW.firm_id AND id = NEW.supervisor_membership_id
                    AND active AND removed_at IS NULL AND profile_name IN ('Administrator', 'AutonomousLawyer')
                FOR SHARE;
                IF NOT FOUND THEN RAISE EXCEPTION 'Ineligible supervisor' USING ERRCODE = '23514'; END IF;
            END IF;
            RETURN NEW;
         END;
         $$;


--
-- Name: check_opportunity_assistant(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.check_opportunity_assistant() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND NEW.responsible_member_id IS DISTINCT FROM OLD.responsible_member_id
                AND NEW.assistant_membership_id IS NOT DISTINCT FROM OLD.assistant_membership_id THEN
                NEW.assistant_membership_id := NULL;
            END IF;
            IF NEW.assistant_membership_id IS NOT NULL AND
                (TG_OP = 'INSERT' OR NEW.assistant_membership_id IS DISTINCT FROM OLD.assistant_membership_id
                    OR NEW.responsible_member_id IS DISTINCT FROM OLD.responsible_member_id
                    OR NEW.firm_id IS DISTINCT FROM OLD.firm_id) THEN
                PERFORM 1 FROM firm_user
                WHERE firm_id = NEW.firm_id AND id = NEW.assistant_membership_id
                    AND active AND removed_at IS NULL AND profile_name = 'SupervisedLawyer'
                    AND supervisor_membership_id = NEW.responsible_member_id
                FOR SHARE;
                IF NOT FOUND THEN RAISE EXCEPTION 'Ineligible assistant' USING ERRCODE = '23514'; END IF;
            END IF;
            RETURN NEW;
         END;
         $$;


--
-- Name: clear_capture_entry_interaction(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.clear_capture_entry_interaction() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            UPDATE channel_capture_entries
            SET interaction_id = NULL
            WHERE firm_id = OLD.firm_id AND interaction_id = OLD.id;
            RETURN OLD;
         END;
         $$;


--
-- Name: clear_crm_supervision(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.clear_crm_supervision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF OLD.profile_id <> NEW.profile_id OR NOT NEW.active OR NEW.removed_at IS NOT NULL THEN
                UPDATE firm_user SET supervisor_membership_id = NULL, updated_at = now()
                WHERE firm_id = NEW.firm_id AND supervisor_membership_id = NEW.id;
            END IF;
            IF OLD.supervisor_membership_id IS DISTINCT FROM NEW.supervisor_membership_id
                OR OLD.profile_id <> NEW.profile_id OR NOT NEW.active OR NEW.removed_at IS NOT NULL THEN
                UPDATE opportunities SET assistant_membership_id = NULL, updated_at = now()
                WHERE firm_id = NEW.firm_id AND assistant_membership_id = NEW.id;
            END IF;
            RETURN NEW;
         END;
         $$;


--
-- Name: clear_ineligible_opportunity_assignments(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.clear_ineligible_opportunity_assignments() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF NOT NEW.active OR NOT EXISTS (
                SELECT 1 FROM profiles WHERE id = NEW.profile_id AND name IN ('Administrator', 'AutonomousLawyer')
            ) THEN
                UPDATE opportunities SET responsible_member_id = NULL, updated_at = CURRENT_TIMESTAMP
                WHERE firm_id = NEW.firm_id AND responsible_member_id = NEW.id;
            END IF;
            RETURN NEW;
         END;
         $$;


--
-- Name: connector_audit_logs_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.connector_audit_logs_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'connector audit logs are append-only'; END;
        $$;


--
-- Name: crm_conflict_similarity(text, text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.crm_conflict_similarity(text, text) RETURNS real
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN CASE WHEN ((char_length($1) >= 8) AND (strpos($1, ' '::text) > 0) AND (char_length($2) >= 8) AND (strpos($2, ' '::text) > 0)) THEN public.similarity($1, $2) ELSE (0)::real END;


--
-- Name: document_validation_results_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.document_validation_results_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'UPDATE' THEN
                    IF coalesce(current_setting('actaz.document_validation_key_rotation', true), '') = 'on'
                       AND (to_jsonb(NEW) - 'issues_json_encrypted' - 'summary_encrypted')
                         = (to_jsonb(OLD) - 'issues_json_encrypted' - 'summary_encrypted') THEN
                        RETURN NEW;
                    END IF;
                    IF (coalesce(current_setting('actaz.erasure', true), '') = 'on'
                        OR coalesce(current_setting('actaz.crm_erasure', true), '') = 'on')
                       AND (to_jsonb(NEW) - 'issues_json_encrypted' - 'summary_encrypted' - 'detected_issue_date' - 'detected_expiry_date')
                         = (to_jsonb(OLD) - 'issues_json_encrypted' - 'summary_encrypted' - 'detected_issue_date' - 'detected_expiry_date') THEN
                        RETURN NEW;
                    END IF;
                ELSIF TG_OP = 'DELETE' THEN
                    IF coalesce(current_setting('actaz.crm_erasure', true), '') = 'on'
                       OR coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                        RETURN OLD;
                    END IF;
                END IF;
                RAISE EXCEPTION 'document validation results are append-only';
            END;
        $$;


--
-- Name: domicilio_openings_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.domicilio_openings_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        -- Re-encrypting the CPF after an APP_KEY rotation (`sealed:rotate-keys`): every other column unchanged.
        IF (to_jsonb(NEW) - 'cpf') = (to_jsonb(OLD) - 'cpf') THEN
            RETURN NEW;
        END IF;
        -- Pseudonymizing a removed member (#81 I11): user id and CPF cleared, the pseudonym set, nothing else changed.
        IF OLD.user_id IS NOT NULL AND NEW.user_id IS NULL AND NEW.cpf IS NULL
           AND OLD.user_pseudonym IS NULL AND NEW.user_pseudonym LIKE 'usuario_removido_%'
           AND (to_jsonb(NEW) - 'user_id' - 'cpf' - 'user_pseudonym')
             = (to_jsonb(OLD) - 'user_id' - 'cpf' - 'user_pseudonym') THEN
            RETURN NEW;
        END IF;
    END IF;
    RAISE EXCEPTION 'domicilio_openings is append-only';
END $$;


--
-- Name: enforce_client_fund_allocation_limit(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_client_fund_allocation_limit() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE receipt_gross BIGINT; already_allocated BIGINT;
            BEGIN
                SELECT gross_cents INTO receipt_gross FROM client_fund_receipts
                    WHERE firm_id=NEW.firm_id AND id=NEW.receipt_id FOR UPDATE;
                IF receipt_gross IS NULL THEN RAISE EXCEPTION 'client fund receipt not found'; END IF;
                IF EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=NEW.firm_id AND receipt_id=NEW.receipt_id) THEN
                    RAISE EXCEPTION 'client fund receipt is reversed';
                END IF;
                SELECT COALESCE(sum(i.gross_cents),0) INTO already_allocated
                    FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=NEW.firm_id AND i.receipt_id=NEW.receipt_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id);
                IF already_allocated + NEW.gross_cents > receipt_gross THEN
                    RAISE EXCEPTION 'client fund receipt allocations exceed receipt amount';
                END IF;
                RETURN NEW;
            END $$;


--
-- Name: enforce_client_fund_expense_statement_once(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_client_fund_expense_statement_once() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE reserved_invoice_id BIGINT; reserved_statement_id BIGINT; updated_rows BIGINT;
            BEGIN
                SELECT invoice_id,client_fund_statement_id INTO reserved_invoice_id,reserved_statement_id FROM case_expenses
                    WHERE firm_id=NEW.firm_id AND id=NEW.expense_id FOR UPDATE;
                IF NOT FOUND THEN RAISE EXCEPTION 'case expense not found'; END IF;
                IF reserved_invoice_id IS NOT NULL THEN
                    RAISE EXCEPTION 'case expense is reserved by a live invoice';
                END IF;
                IF reserved_statement_id IS NOT NULL THEN
                    RAISE EXCEPTION 'case expense is already reserved by an active client fund statement';
                END IF;
                IF EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=NEW.firm_id AND r.statement_id=NEW.statement_id) THEN
                    RAISE EXCEPTION 'cannot allocate an expense to a reversed client fund statement';
                END IF;
                IF EXISTS(SELECT 1 FROM client_fund_statement_expenses e
                    JOIN client_fund_statements s ON s.firm_id=e.firm_id AND s.id=e.statement_id
                    WHERE e.firm_id=NEW.firm_id AND e.expense_id=NEW.expense_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)) THEN
                    RAISE EXCEPTION 'case expense is already allocated to an active client fund statement';
                END IF;
                PERFORM set_config('actaz.case_expense_state','on',true);
                PERFORM set_config('actaz.case_expense_client_fund','on',true);
                UPDATE case_expenses SET client_fund_statement_id=NEW.statement_id
                    WHERE firm_id=NEW.firm_id AND id=NEW.expense_id AND invoice_id IS NULL AND client_fund_statement_id IS NULL;
                GET DIAGNOSTICS updated_rows = ROW_COUNT;
                PERFORM set_config('actaz.case_expense_client_fund','off',true);
                PERFORM set_config('actaz.case_expense_state','off',true);
                IF updated_rows=0 THEN RAISE EXCEPTION 'case expense reservation changed'; END IF;
                RETURN NEW;
            END $$;


--
-- Name: finance_accounts_no_delete(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_accounts_no_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'finance accounts must be deactivated, not deleted'; END;
        $$;


--
-- Name: finance_budget_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_budget_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance budgets are retained'; END IF;
                RETURN COALESCE(NEW, OLD);
            END; $$;


--
-- Name: finance_budget_no_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_budget_no_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'finance budgets are retained'; END; $$;


--
-- Name: finance_category_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_category_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.code IS DISTINCT FROM OLD.code AND OLD.code IN (
                    'honorarios_contratuais','honorarios_exito','honorarios_sucumbencia',
                    'reembolso_despesas','aluguel','salarios','impostos','software',
                    'custas_adiantadas','valores_terceiros','pro_labore','distribuicao_lucros',
                    'adiantamento_distribuicao_lucros','transferencia_contas','despesa_pessoal'
                ) THEN
                    RAISE EXCEPTION 'default finance category codes are immutable';
                END IF;
                -- Application mutations lock finance settings before category, account(s), then entries.
                -- A direct SQL UPDATE may already hold this category row before this trigger requests the
                -- firm row; PostgreSQL aborts a deadlock participant, so no conflicting write can commit.
                IF NEW.nature IS DISTINCT FROM OLD.nature THEN
                    PERFORM id FROM firms WHERE id = OLD.firm_id FOR UPDATE;
                    PERFORM id FROM finance_categories WHERE firm_id = OLD.firm_id AND id = OLD.id FOR UPDATE;
                    IF OLD.code = 'transferencia_contas' THEN
                        RAISE EXCEPTION 'reserved transfer category nature is immutable';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = OLD.firm_id AND category_id = OLD.id) THEN
                        RAISE EXCEPTION 'category nature cannot change after use';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: finance_document_retention_until(bigint, bigint, date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_document_retention_until(p_firm_id bigint, p_contact_id bigint, p_additional_date date DEFAULT NULL::date) RETURNS date
    LANGUAGE plpgsql STABLE
    AS $$
         DECLARE last_activity DATE; mandate_end DATE; financial_until DATE; mandate_until DATE;
         BEGIN
             SELECT max(activity_on) INTO last_activity FROM (
                 SELECT i.issued_on AS activity_on FROM invoices i WHERE i.firm_id=p_firm_id AND i.client_contact_id=p_contact_id AND i.issued_on IS NOT NULL
                 UNION ALL SELECT s.paid_on FROM finance_title_settlements s JOIN finance_title_links l ON l.firm_id=s.firm_id AND l.title_id=s.title_id WHERE s.firm_id=p_firm_id AND l.contact_id=p_contact_id
                 UNION ALL SELECT e.occurred_on FROM finance_entries e JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id WHERE e.firm_id=p_firm_id AND l.contact_id=p_contact_id
                 UNION ALL SELECT r.cleared_on FROM client_fund_receipts r WHERE r.firm_id=p_firm_id AND r.contact_id=p_contact_id
                 UNION ALL SELECT s.transferred_on FROM client_fund_statements s WHERE s.firm_id=p_firm_id AND s.contact_id=p_contact_id
                 UNION ALL SELECT sr.reversed_on FROM client_fund_statement_reversals sr JOIN client_fund_statements s ON s.firm_id=sr.firm_id AND s.id=sr.statement_id WHERE s.firm_id=p_firm_id AND s.contact_id=p_contact_id
                 UNION ALL SELECT rr.reversed_on FROM client_fund_receipt_reversals rr JOIN client_fund_receipts r ON r.firm_id=rr.firm_id AND r.id=rr.receipt_id WHERE r.firm_id=p_firm_id AND r.contact_id=p_contact_id
                 UNION ALL SELECT ce.paid_on FROM case_expenses ce JOIN legal_cases lc ON lc.firm_id=ce.firm_id AND lc.id=ce.legal_case_id WHERE ce.firm_id=p_firm_id AND lc.contact_id=p_contact_id AND ce.paid_on IS NOT NULL
                 UNION ALL SELECT o.received_on FROM case_expense_opponent_reimbursements o JOIN case_expenses ce ON ce.firm_id=o.firm_id AND ce.id=o.expense_id JOIN legal_cases lc ON lc.firm_id=ce.firm_id AND lc.id=ce.legal_case_id WHERE o.firm_id=p_firm_id AND lc.contact_id=p_contact_id
             ) activity;
             SELECT contract_mandate_ended_on INTO mandate_end FROM contacts WHERE firm_id=p_firm_id AND id=p_contact_id;
             last_activity := GREATEST(last_activity,p_additional_date);
             IF last_activity IS NOT NULL THEN financial_until := make_date(EXTRACT(YEAR FROM last_activity)::INTEGER + 6,1,1); END IF;
             IF mandate_end IS NOT NULL THEN mandate_until := (mandate_end + INTERVAL '5 years')::date; END IF;
             RETURN GREATEST(financial_until,mandate_until);
         END; $$;


--
-- Name: finance_tax_proceeding_invoice_delete_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_tax_proceeding_invoice_delete_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.status='rascunho' AND EXISTS (SELECT 1 FROM firms WHERE id=OLD.firm_id AND finance_tax_proceeding_open)
                THEN RAISE EXCEPTION 'invoice deletion is suspended during tax proceeding'; END IF;
                RETURN OLD;
            END; $$;


--
-- Name: finance_tax_proceeding_invoice_item_delete_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_tax_proceeding_invoice_item_delete_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF EXISTS (SELECT 1 FROM invoices i JOIN firms f ON f.id=i.firm_id
                    WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id AND i.status='rascunho' AND f.finance_tax_proceeding_open)
                THEN RAISE EXCEPTION 'invoice item deletion is suspended during tax proceeding'; END IF;
                RETURN OLD;
            END; $$;


--
-- Name: finance_tax_proceeding_note_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_tax_proceeding_note_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.finance_tax_proceeding_open AND length(btrim(COALESCE(NEW.finance_tax_proceeding_note_encrypted,''))) = 0
                THEN RAISE EXCEPTION 'an open tax proceeding requires a note'; END IF;
                IF NOT NEW.finance_tax_proceeding_open THEN NEW.finance_tax_proceeding_note_encrypted := NULL; END IF;
                RETURN NEW;
            END; $$;


--
-- Name: finance_title_category_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_title_category_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.nature IS DISTINCT FROM OLD.nature AND EXISTS (
                    SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND category_id=OLD.id
                ) THEN RAISE EXCEPTION 'category nature cannot change after use by a finance title'; END IF;
                RETURN NEW;
            END; $$;


--
-- Name: finance_title_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_title_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE nature TEXT; category_code TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF TG_OP = 'INSERT' AND NEW.status IS DISTINCT FROM 'aberto' THEN
                    RAISE EXCEPTION 'new finance titles must start open';
                END IF;
                IF TG_OP = 'UPDATE' AND current_setting('actaz.finance_title_description_rotation', true) = 'on'
                   AND (NEW.description IS DISTINCT FROM OLD.description
                        OR NEW.cancellation_reason_encrypted IS DISTINCT FROM OLD.cancellation_reason_encrypted)
                   AND (to_jsonb(NEW) - 'description' - 'cancellation_reason_encrypted') =
                       (to_jsonb(OLD) - 'description' - 'cancellation_reason_encrypted') THEN
                    RETURN NEW;
                END IF;
                IF TG_OP = 'UPDATE' AND (NEW.amount_cents, NEW.kind, NEW.firm_id, NEW.category_id)
                   IS DISTINCT FROM (OLD.amount_cents, OLD.kind, OLD.firm_id, OLD.category_id)
                   AND EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = OLD.firm_id AND title_id = OLD.id) THEN
                    RAISE EXCEPTION 'settled title fields are immutable';
                END IF;
                IF TG_OP = 'INSERT' THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio') THEN 'passivo_terceiros'
                        ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio')
                        THEN 'passivo_terceiros' ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND COALESCE(current_setting('actaz.finance_title_status',true),'') <> 'on' AND NEW.status <> 'cancelado'
                THEN RAISE EXCEPTION 'title status is derived from settlements'; END IF;
                IF NEW.status='cancelado' AND OLD.status IS DISTINCT FROM 'cancelado' THEN
                    IF EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND (i.receivable_title_id=OLD.id OR i.expense_receivable_title_id=OLD.id) AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'') <> 'on'
                    THEN RAISE EXCEPTION 'cancele pela fatura'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id AND reversed_by_entry_id IS NULL)
                    THEN RAISE EXCEPTION 'titles with active settlements cannot be cancelled'; END IF;
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: finance_title_no_truncate(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_title_no_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'finance title records are retained'; END; $$;


--
-- Name: finance_title_settlement_guard(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_title_settlement_guard() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE title finance_titles%ROWTYPE; active_principal BIGINT; expected_direction TEXT;
                    entry finance_entries%ROWTYPE; reverse finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance title settlements are append-only'; END IF;
                IF TG_OP = 'INSERT' AND NEW.reversed_by_entry_id IS NOT NULL THEN
                    RAISE EXCEPTION 'new settlements cannot be pre-reversed';
                END IF;
                IF TG_OP = 'UPDATE' THEN
                    IF (NEW.firm_id, NEW.title_id, NEW.entry_id, NEW.principal_cents, NEW.acrescimo_cents,
                        NEW.desconto_cents, NEW.paid_on, NEW.created_at)
                       IS DISTINCT FROM (OLD.firm_id, OLD.title_id, OLD.entry_id, OLD.principal_cents,
                        OLD.acrescimo_cents, OLD.desconto_cents, OLD.paid_on, OLD.created_at)
                       OR OLD.reversed_by_entry_id IS NOT NULL OR NEW.reversed_by_entry_id IS NULL THEN
                        RAISE EXCEPTION 'settlement reversal is append-only';
                    END IF;
                    SELECT * INTO reverse FROM finance_entries WHERE firm_id = OLD.firm_id AND id = NEW.reversed_by_entry_id;
                    IF NOT FOUND OR reverse.reverses_entry_id IS DISTINCT FROM OLD.entry_id THEN
                        RAISE EXCEPTION 'settlement must reference its ledger reversal';
                    END IF;
                    RETURN NEW;
                END IF;
                SELECT * INTO title FROM finance_titles WHERE firm_id = NEW.firm_id AND id = NEW.title_id FOR UPDATE;
                IF NOT FOUND OR title.status = 'cancelado' THEN RAISE EXCEPTION 'title is unavailable'; END IF;
                SELECT COALESCE(sum(principal_cents), 0) INTO active_principal FROM finance_title_settlements
                    WHERE firm_id = NEW.firm_id AND title_id = NEW.title_id AND reversed_by_entry_id IS NULL;
                IF active_principal + NEW.principal_cents > title.amount_cents THEN
                    RAISE EXCEPTION 'settlement principal exceeds title balance';
                END IF;
                SELECT * INTO entry FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.entry_id;
                expected_direction := CASE title.kind WHEN 'pagar' THEN 'saida' ELSE 'entrada' END;
                IF NOT FOUND OR entry.direction <> expected_direction
                    OR entry.category_id <> title.category_id
                    OR entry.amount_cents <> NEW.principal_cents + NEW.acrescimo_cents - NEW.desconto_cents
                    OR entry.occurred_on <> NEW.paid_on OR entry.competence_month <> title.competence_month THEN
                    RAISE EXCEPTION 'settlement ledger entry does not match title';
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: finance_title_settlement_status(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.finance_title_settlement_status() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE target_firm BIGINT; target_title BIGINT; paid BIGINT; original BIGINT; current_status TEXT;
            BEGIN
                target_firm := NEW.firm_id; target_title := NEW.title_id;
                SELECT amount_cents, status INTO original, current_status FROM finance_titles
                    WHERE firm_id = target_firm AND id = target_title FOR UPDATE;
                IF current_status <> 'cancelado' THEN
                    SELECT COALESCE(sum(principal_cents), 0) INTO paid FROM finance_title_settlements
                        WHERE firm_id = target_firm AND title_id = target_title AND reversed_by_entry_id IS NULL;
                    PERFORM set_config('actaz.finance_title_status', 'on', true);
                    UPDATE finance_titles SET status = CASE WHEN paid = 0 THEN 'aberto'
                        WHEN paid >= original THEN 'quitado' ELSE 'parcial' END
                        WHERE firm_id = target_firm AND id = target_title;
                    PERFORM set_config('actaz.finance_title_status', 'off', true);
                END IF;
                RETURN NULL;
            END; $$;


--
-- Name: firm_user_default_rate_band(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.firm_user_default_rate_band() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.rate_band_id IS NULL THEN
                    SELECT id INTO NEW.rate_band_id FROM rate_bands WHERE firm_id = NEW.firm_id AND code = 'associado_pleno';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: firms_finance_defaults(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.firms_finance_defaults() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.legal_form = 'autonomo_pf' THEN
                    NEW.revenue_recognition := 'caixa';
                ELSIF current_setting('actaz.finance_recognition_override', true) IS DISTINCT FROM 'on'
                    AND (TG_OP = 'INSERT' OR (NEW.tax_regime IS DISTINCT FROM OLD.tax_regime
                    AND NEW.revenue_recognition IS NOT DISTINCT FROM OLD.revenue_recognition)) THEN
                    IF NEW.tax_regime IN ('simples_nacional', 'lucro_presumido', 'carne_leao') THEN
                        NEW.revenue_recognition := 'caixa';
                    ELSE
                        NEW.revenue_recognition := 'competencia';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: firms_seed_rate_bands(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.firms_seed_rate_bands() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN PERFORM seed_rate_bands(NEW.id); RETURN NEW; END;
        $$;


--
-- Name: funnel_stage_name_key(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.funnel_stage_name_key(name text) RETURNS text
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN lower(public.unaccent('public.unaccent'::regdictionary, btrim(name)));


--
-- Name: guard_billed_time_entry(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_billed_time_entry() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.status='faturado' THEN
                    IF TG_OP='DELETE' OR NOT (
                        (COALESCE(current_setting('actaz.invoice_cancel',true),'')='on' AND NEW.status='aprovado' AND NEW.invoice_id IS NULL
                          AND OLD.invoice_id IS NOT NULL AND EXISTS (SELECT 1 FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id
                              AND status='cancelada' AND cancellation_txid=txid_current())
                          AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.description,NEW.billable,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.created_at,NEW.updated_at)
                              IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.description,OLD.billable,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.created_at,OLD.updated_at)) OR
                        (COALESCE(current_setting('actaz.timesheets_key_rotation',true),'')='on' AND NEW.description IS DISTINCT FROM OLD.description
                          AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                              IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at))
                    ) THEN RAISE EXCEPTION 'billed time entries are immutable'; END IF;
                END IF;
                IF TG_OP='DELETE' AND OLD.status NOT IN ('rascunho','enviado') THEN RAISE EXCEPTION 'only draft or submitted time entries may be deleted'; END IF;
                IF TG_OP='DELETE' THEN RETURN OLD; END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_case_expense_client_fund_pointer_change(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_case_expense_client_fund_pointer_change() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.client_fund_statement_id IS DISTINCT FROM OLD.client_fund_statement_id
                   AND current_setting('actaz.case_expense_client_fund',true) IS DISTINCT FROM 'on' THEN
                    RAISE EXCEPTION 'client fund expense reservation is managed by statement allocation';
                END IF;
                RETURN NEW;
            END $$;


--
-- Name: guard_case_expense_client_fund_statement(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_case_expense_client_fund_statement() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.invoice_id IS NOT NULL THEN
                    IF NEW.client_fund_statement_id IS NOT NULL THEN
                        RAISE EXCEPTION 'an expense cannot be reserved by an invoice and statement';
                    END IF;
                    IF TG_OP='UPDATE' AND OLD.client_fund_statement_id IS NOT NULL THEN
                        RAISE EXCEPTION 'case expense is allocated to an active client fund statement';
                    END IF;
                    IF EXISTS(SELECT 1 FROM client_fund_statement_expenses se
                        JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
                        WHERE se.firm_id=NEW.firm_id AND se.expense_id=NEW.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) THEN
                        RAISE EXCEPTION 'case expense is allocated to an active client fund statement';
                    END IF;
                END IF;
                RETURN NEW;
            END $$;


--
-- Name: guard_case_expense_title_invoice_reservation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_case_expense_title_invoice_reservation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.active THEN
                    PERFORM 1 FROM case_expenses WHERE firm_id=NEW.firm_id AND id=NEW.expense_id FOR UPDATE;
                    IF EXISTS (SELECT 1 FROM case_expenses e WHERE e.firm_id=NEW.firm_id AND e.id=NEW.expense_id AND e.invoice_id IS NOT NULL
                        AND NOT EXISTS (SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                            WHERE i.firm_id=e.firm_id AND i.id=e.invoice_id AND i.status='emitida'
                              AND i.expense_receivable_title_id=NEW.title_id AND ii.kind='despesa' AND ii.case_expense_id=e.id)) THEN
                        RAISE EXCEPTION 'expense is reserved by an invoice';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_client_fund_immutable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_client_fund_immutable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='UPDATE' AND current_setting('actaz.client_fund_key_rotation',true)='on' AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)->'description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'description_encrypted') AND
                     (to_jsonb(NEW)-'description_encrypted')=(to_jsonb(OLD)-'description_encrypted')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND ((to_jsonb(NEW)->'tax_description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'tax_description_encrypted') OR
                     (to_jsonb(NEW)->'proof_reference_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'proof_reference_encrypted')) AND
                     (to_jsonb(NEW)-'tax_description_encrypted'-'proof_reference_encrypted')=(to_jsonb(OLD)-'tax_description_encrypted'-'proof_reference_encrypted')) OR
                    (TG_TABLE_NAME IN ('client_fund_statement_reversals','client_fund_receipt_reversals') AND
                     (to_jsonb(NEW)->'reason_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'reason_encrypted') AND
                     (to_jsonb(NEW)-'reason_encrypted')=(to_jsonb(OLD)-'reason_encrypted'))) THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND current_setting('actaz.crm_merge',true)='on' AND
                   (to_jsonb(NEW)->'contact_id') IS DISTINCT FROM (to_jsonb(OLD)->'contact_id') AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id'))) THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'client fund financial records are immutable';
            END $$;


--
-- Name: guard_finance_entry(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_finance_entry() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE entry_nature TEXT; firm_form TEXT; account_active BOOLEAN; category_active BOOLEAN;
                    original finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'UPDATE' THEN
                    IF current_setting('actaz.finance_description_rotation', true) = 'on'
                       AND (NEW.description IS DISTINCT FROM OLD.description
                            OR NEW.reversal_reason_encrypted IS DISTINCT FROM OLD.reversal_reason_encrypted)
                       AND (to_jsonb(NEW) - 'description' - 'reversal_reason_encrypted') =
                           (to_jsonb(OLD) - 'description' - 'reversal_reason_encrypted') THEN
                        RETURN NEW;
                    END IF;
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'DELETE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'TRUNCATE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                END IF;
                SELECT legal_form INTO firm_form FROM firms WHERE id = NEW.firm_id FOR SHARE;
                SELECT nature, active INTO entry_nature, category_active FROM finance_categories
                    WHERE firm_id = NEW.firm_id AND id = NEW.category_id FOR SHARE;
                SELECT active INTO account_active FROM finance_accounts
                    WHERE firm_id = NEW.firm_id AND id = NEW.account_id FOR SHARE;
                IF firm_form IS NULL OR entry_nature IS NULL OR account_active IS NULL OR category_active IS NULL
                   OR (NEW.reverses_entry_id IS NULL AND
                       (account_active IS DISTINCT FROM TRUE OR category_active IS DISTINCT FROM TRUE)) THEN
                    RAISE EXCEPTION 'finance entry requires same-firm settings, category and an active account';
                END IF;
                IF (entry_nature = 'transferencia') <> (NEW.transfer_group_id IS NOT NULL) THEN
                    RAISE EXCEPTION 'transfer entries require the reserved transfer group';
                END IF;
                IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf' AND NEW.reverses_entry_id IS NULL THEN
                    RAISE EXCEPTION 'Despesa pessoal não pode ser lançada nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição.';
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT * INTO original FROM finance_entries
                    WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR SHARE;
                    IF NOT FOUND OR original.amount_cents <> NEW.amount_cents
                       OR original.direction = NEW.direction OR original.account_id <> NEW.account_id
                       OR original.category_id <> NEW.category_id THEN
                        RAISE EXCEPTION 'reversal must keep original category, account and amount with opposite direction';
                    END IF;
                    IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf'
                       AND (SELECT c.nature FROM finance_categories c
                            WHERE c.firm_id = original.firm_id AND c.id = original.category_id) <> 'despesa_pessoal' THEN
                        RAISE EXCEPTION 'society personal expense reversal is allowed only for a historical PF expense';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND reverses_entry_id = original.id) THEN
                        RAISE EXCEPTION 'entry already reversed';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: guard_finance_title_settlement_reversal(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_finance_title_settlement_reversal() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL
                   AND current_setting('actaz.finance_title_settlement_undo', true) IS DISTINCT FROM 'on'
                   AND EXISTS (SELECT 1 FROM finance_title_settlements
                       WHERE firm_id = NEW.firm_id AND entry_id = NEW.reverses_entry_id
                         AND reversed_by_entry_id IS NULL) THEN
                    RAISE EXCEPTION 'settlement entries must be reversed through title settlement undo';
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_invoice(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_invoice() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE old_has_nsfe BOOLEAN;
            BEGIN
                IF TG_OP='DELETE' THEN
                    IF OLD.status='rascunho' AND COALESCE(current_setting('actaz.invoice_draft_delete',true),'')='on' THEN RETURN OLD; END IF;
                    RAISE EXCEPTION 'invoices are retained';
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='rascunho' THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND (NEW.service_description IS DISTINCT FROM OLD.service_description
                     OR NEW.free_text_encrypted IS DISTINCT FROM OLD.free_text_encrypted
                     OR NEW.nsfe_xml_encrypted IS DISTINCT FROM OLD.nsfe_xml_encrypted
                     OR NEW.cancellation_reason_encrypted IS DISTINCT FROM OLD.cancellation_reason_encrypted)
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires its linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NULL AND NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires its linked reimbursement title';
                    END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.expense_receivable_title_id IS NULL THEN RAISE EXCEPTION 'invoice requires a receivable title'; END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match its subtotals';
                    END IF;
                    IF EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND kind='tempo'
                       AND (minutes_snapshot IS NULL OR worked_on_snapshot IS NULL OR rate_cents_snapshot IS NULL OR band_code_snapshot IS NULL))
                    THEN RAISE EXCEPTION 'time invoice items require immutable issue snapshots'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada') AND NEW.status=OLD.status
                   AND ROW(NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted) IS DISTINCT FROM ROW(OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted) THEN
                    old_has_nsfe:=OLD.nsfe_number IS NOT NULL OR OLD.nsfe_issued_on IS NOT NULL OR OLD.nsfe_xml_encrypted IS NOT NULL;
                    IF old_has_nsfe OR (NEW.nsfe_number IS NULL)<>(NEW.nsfe_issued_on IS NULL)
                       OR ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                       NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                       OLD.net_cents,OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted,OLD.receivable_title_id,
                       OLD.expense_receivable_title_id,OLD.created_by,OLD.created_at)
                THEN
                    NEW.cancellation_txid:=txid_current();
                    IF NEW.cancellation_reason_encrypted IS NULL THEN RAISE EXCEPTION 'cancellation reason is required'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id IN (OLD.receivable_title_id,OLD.expense_receivable_title_id) AND reversed_by_entry_id IS NULL)
                       OR (OLD.receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                       OR (OLD.expense_receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.expense_receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                    THEN RAISE EXCEPTION 'invoice cancellation requires its unsettled receivable titles to be cancelled'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$;


--
-- Name: guard_invoice_expense_item(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_invoice_expense_item() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE invoice_status TEXT;
            BEGIN
                IF TG_OP='DELETE' THEN RETURN OLD; END IF;
                IF NEW.kind<>'despesa' THEN RETURN NEW; END IF;
                SELECT status INTO invoice_status FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id FOR UPDATE;
                IF TG_OP='UPDATE' AND invoice_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.case_expense_id,NEW.quantity_minutes,NEW.amount_cents,
                       NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.reservation_active,NEW.legal_case_id_snapshot,NEW.case_number_snapshot,
                       NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.member_name_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.case_expense_id,OLD.quantity_minutes,OLD.amount_cents,
                       OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.reservation_active,OLD.legal_case_id_snapshot,OLD.case_number_snapshot,
                       OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.member_name_snapshot,OLD.created_at)
                   AND NEW.description IS DISTINCT FROM OLD.description THEN RETURN NEW; END IF;
                IF NOT FOUND OR invoice_status<>'rascunho' THEN RAISE EXCEPTION 'expense invoice items require a draft invoice'; END IF;
                PERFORM 1 FROM case_expenses WHERE firm_id=NEW.firm_id AND id=NEW.case_expense_id FOR UPDATE;
                IF NOT EXISTS (
                    SELECT 1 FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                    WHERE e.firm_id=NEW.firm_id AND e.id=NEW.case_expense_id AND e.invoice_id=NEW.invoice_id
                      AND e.status='registrada' AND e.reimbursable AND e.funding_state='adiantada_escritorio_pendente'
                      AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                      AND NEW.amount_cents=case_expense_outstanding_cents(e.firm_id,e.id)
                      AND EXISTS (SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                      AND NOT EXISTS (SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)) THEN
                    RAISE EXCEPTION 'invoice expense item must match an eligible reimbursable expense';
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_invoice_expense_receivable(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_invoice_expense_receivable() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE fee_title finance_titles%ROWTYPE; expense_title finance_titles%ROWTYPE;
            BEGIN
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF NEW.receivable_title_id IS NOT NULL THEN
                        SELECT * INTO fee_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.receivable_title_id;
                        IF NOT FOUND OR fee_title.kind<>'receber' OR fee_title.amount_cents<>NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents
                           OR NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.receivable_title_id AND contact_id=NEW.client_contact_id) THEN
                            RAISE EXCEPTION 'invoice fee title does not match its fee subtotal';
                        END IF;
                    ELSIF NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires a linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NOT NULL THEN
                        SELECT * INTO expense_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.expense_receivable_title_id;
                        IF NOT FOUND OR expense_title.kind<>'receber' OR expense_title.amount_cents<>NEW.expense_cents
                           OR expense_title.category_id<>(SELECT id FROM finance_categories WHERE firm_id=NEW.firm_id AND code='reembolso_despesas')
                           OR NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.expense_receivable_title_id AND contact_id=NEW.client_contact_id) THEN
                            RAISE EXCEPTION 'invoice expense title does not match its reimbursement subtotal';
                        END IF;
                    ELSIF NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires a linked reimbursement title';
                    END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match fee and expense subtotals';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_invoice_item(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_invoice_item() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE old_status TEXT; new_status TEXT; stored_cancellation_txid BIGINT;
            BEGIN
                IF TG_OP IN ('UPDATE','DELETE') THEN
                    SELECT status INTO old_status FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id FOR UPDATE;
                    IF NOT FOUND THEN RAISE EXCEPTION 'invoice does not exist'; END IF;
                ELSE
                    old_status := 'rascunho';
                END IF;
                IF TG_OP='DELETE' THEN
                    IF old_status<>'rascunho' THEN RAISE EXCEPTION 'issued invoice items are immutable'; END IF;
                    RETURN OLD;
                END IF;
                SELECT i.status,i.cancellation_txid INTO new_status,stored_cancellation_txid FROM invoices i WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id FOR UPDATE;
                IF NOT FOUND THEN RAISE EXCEPTION 'invoice does not exist'; END IF;
                IF TG_OP='UPDATE' AND old_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.quantity_minutes,NEW.amount_cents,
                       NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.reservation_active,NEW.legal_case_id_snapshot,
                       NEW.case_number_snapshot,NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,
                       NEW.band_code_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.quantity_minutes,OLD.amount_cents,
                       OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.reservation_active,OLD.legal_case_id_snapshot,
                       OLD.case_number_snapshot,OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,
                       OLD.band_code_snapshot,OLD.created_at)
                   AND (NEW.description IS DISTINCT FROM OLD.description OR NEW.member_name_snapshot IS DISTINCT FROM OLD.member_name_snapshot)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND new_status='cancelada' AND old_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND stored_cancellation_txid=txid_current()
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.description,NEW.quantity_minutes,
                       NEW.amount_cents,NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.legal_case_id_snapshot,
                       NEW.case_number_snapshot,NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,
                       NEW.band_code_snapshot,NEW.member_name_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.description,OLD.quantity_minutes,
                       OLD.amount_cents,OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.legal_case_id_snapshot,
                       OLD.case_number_snapshot,OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,
                       OLD.band_code_snapshot,OLD.member_name_snapshot,OLD.created_at)
                   AND OLD.reservation_active AND NOT NEW.reservation_active THEN RETURN NEW; END IF;
                IF old_status IS DISTINCT FROM 'rascunho' OR new_status IS DISTINCT FROM 'rascunho' THEN
                    RAISE EXCEPTION 'issued invoice items are immutable';
                END IF;
                IF NEW.reservation_active AND (TG_OP='INSERT' OR NOT OLD.reservation_active OR OLD.time_entry_id IS DISTINCT FROM NEW.time_entry_id
                   OR OLD.invoice_id IS DISTINCT FROM NEW.invoice_id) AND
                   (NEW.kind<>'tempo' OR NOT EXISTS (
                     SELECT 1 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                     WHERE te.firm_id=NEW.firm_id AND te.id=NEW.time_entry_id AND te.status='aprovado' AND te.billable
                       AND te.invoice_id IS NULL AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                       AND NEW.quantity_minutes=te.minutes AND NEW.amount_cents=trunc((te.rate_cents_snapshot::numeric*te.minutes+30)/60)::bigint))
                THEN RAISE EXCEPTION 'invoice item must reserve an approved billable entry for the invoice client'; END IF;
                IF NEW.kind='manual' AND NEW.amount_cents<=0 THEN RAISE EXCEPTION 'manual invoice items must be positive'; END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_invoice_time_entry(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_invoice_time_entry() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE target invoices%ROWTYPE;
            BEGIN
                IF TG_OP='UPDATE' AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id THEN
                    IF NEW.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id;
                        IF target.status<>'rascunho' OR NEW.status<>'aprovado' OR NOT EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.invoice_id AND time_entry_id=NEW.id AND reservation_active)
                        THEN RAISE EXCEPTION 'time entry reservation requires a draft invoice item'; END IF;
                    ELSIF OLD.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id;
                        IF NOT ((target.status='cancelada' AND target.cancellation_txid=txid_current()
                            AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on') OR
                            (target.status='rascunho' AND COALESCE(current_setting('actaz.invoice_draft_release',true),'')='on'))
                        THEN RAISE EXCEPTION 'time entry invoice link can only clear during draft release or same-transaction cancellation'; END IF;
                    END IF;
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: guard_proposal_version(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_proposal_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.status <> 'draft' AND (
                    OLD.status <> 'sent' OR NEW.status NOT IN ('accepted', 'rejected', 'expired')
                    OR (to_jsonb(OLD) - ARRAY['status', 'resolved_on'])
                        IS DISTINCT FROM (to_jsonb(NEW) - ARRAY['status', 'resolved_on'])
                ) THEN
                    RAISE EXCEPTION 'issued proposal versions are immutable';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: guard_time_entry_day_total(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_time_entry_day_total() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE day_total INTEGER; old_key BIGINT; new_key BIGINT;
            BEGIN
                new_key := hashtextextended(NEW.firm_id::text || ':' || NEW.membership_id::text || ':' || NEW.worked_on::text, 0);
                IF TG_OP = 'UPDATE' THEN
                    old_key := hashtextextended(OLD.firm_id::text || ':' || OLD.membership_id::text || ':' || OLD.worked_on::text, 0);
                    IF old_key < new_key THEN
                        PERFORM pg_advisory_xact_lock(old_key);
                        PERFORM pg_advisory_xact_lock(new_key);
                    ELSE
                        PERFORM pg_advisory_xact_lock(new_key);
                        PERFORM pg_advisory_xact_lock(old_key);
                    END IF;
                ELSE
                    PERFORM pg_advisory_xact_lock(new_key);
                END IF;
                SELECT COALESCE(SUM(minutes), 0) INTO day_total FROM time_entries
                    WHERE firm_id = NEW.firm_id AND membership_id = NEW.membership_id AND worked_on = NEW.worked_on
                    AND id IS DISTINCT FROM NEW.id;
                IF day_total + NEW.minutes > 1440 THEN
                    RAISE EXCEPTION 'member daily time limit exceeded' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END;
        $$;


--
-- Name: guard_time_entry_transition(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.guard_time_entry_transition() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF TG_OP='UPDATE' AND OLD.status IS DISTINCT FROM NEW.status AND NOT (
                    (OLD.status='rascunho' AND NEW.status='enviado') OR (OLD.status='enviado' AND NEW.status='aprovado') OR
                    (OLD.status='aprovado' AND NEW.status='enviado') OR (OLD.status='aprovado' AND NEW.status='faturado') OR
                    (OLD.status='faturado' AND NEW.status='aprovado' AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                       AND NEW.invoice_id IS NULL AND OLD.invoice_id IS NOT NULL AND EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id AND i.status='cancelada' AND i.cancellation_txid=txid_current()))
                ) THEN RAISE EXCEPTION 'invalid time entry status transition'; END IF;
                IF OLD.invoice_id IS NOT NULL AND OLD.status='aprovado' AND NEW.status IS DISTINCT FROM OLD.status AND NEW.status<>'faturado'
                THEN RAISE EXCEPTION 'reserved time entries cannot leave approved status'; END IF;
                IF OLD.status='aprovado' AND NEW.status='faturado' AND NOT EXISTS (
                    SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                    WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id AND i.status='emitida' AND ii.time_entry_id=NEW.id AND ii.reservation_active)
                THEN RAISE EXCEPTION 'billing requires an emitted invoice item'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND NOT (COALESCE(current_setting('actaz.timesheets_key_rotation',true),'')='on'
                    AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                      IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at))
                   AND (NEW.minutes IS DISTINCT FROM OLD.minutes OR NEW.worked_on IS DISTINCT FROM OLD.worked_on OR NEW.description IS DISTINCT FROM OLD.description OR NEW.billable IS DISTINCT FROM OLD.billable OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.membership_id IS DISTINCT FROM OLD.membership_id)
                THEN RAISE EXCEPTION 'approved time entries are immutable'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND (NEW.rate_cents_snapshot IS DISTINCT FROM OLD.rate_cents_snapshot OR NEW.band_code_snapshot IS DISTINCT FROM OLD.band_code_snapshot)
                   AND NOT (OLD.status='aprovado' AND NEW.status='enviado' AND NEW.rate_cents_snapshot IS NULL AND NEW.band_code_snapshot IS NULL AND OLD.invoice_id IS NULL AND NEW.invoice_id IS NULL)
                THEN RAISE EXCEPTION 'approved rate snapshots are immutable'; END IF;
                RETURN NEW;
            END; $$;


--
-- Name: protect_crm_conflict_record(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.protect_crm_conflict_record() RETURNS trigger
    LANGUAGE plpgsql
    AS $_$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN OLD;
            END IF;
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_conflict_rotation', true) = 'on'
               AND (to_jsonb(OLD) - ARRAY['subject_name', 'opposing_party_names', 'subject_document',
                                          'subject_document_index', 'opposing_parties'])
                   = (to_jsonb(NEW) - ARRAY['subject_name', 'opposing_party_names', 'subject_document',
                                          'subject_document_index', 'opposing_parties'])
               AND jsonb_path_query_array(OLD.opposing_parties, '$[*].name_key')
                   = jsonb_path_query_array(NEW.opposing_parties, '$[*].name_key') THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'CRM conflict records are append-only';
         END $_$;


--
-- Name: protect_issued_proposal_removal(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.protect_issued_proposal_removal() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND (OLD.status = 'draft' OR current_setting('actaz.crm_erasure', true) = 'on') THEN
                RETURN OLD;
            END IF;
            RAISE EXCEPTION 'Issued proposals may only be removed by CRM erasure';
         END $$;


--
-- Name: protect_terminal_funnel_stages(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.protect_terminal_funnel_stages() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF (TG_OP = 'DELETE' AND EXISTS (SELECT 1 FROM firms WHERE id = OLD.firm_id))
               OR (TG_OP = 'UPDATE' AND (NEW.firm_id, NEW.kind) IS DISTINCT FROM (OLD.firm_id, OLD.kind))
            THEN
                RAISE EXCEPTION 'Terminal funnel stages belong to the firm';
            END IF;
            IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
            RETURN NEW;
         END;
         $$;


--
-- Name: reject_access_review_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_access_review_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            RAISE EXCEPTION 'access_reviews is append-only';
        END;
        $$;


--
-- Name: reject_confidential_access_log_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_confidential_access_log_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'confidential_access_logs is append-only';
        END;
        $$;


--
-- Name: reject_conflict_clearance_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_conflict_clearance_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Conflict clearance evidence is append-only';
         END;
         $$;


--
-- Name: reject_contact_consent_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_contact_consent_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_merge', true) = 'on'
               AND (to_jsonb(NEW) - 'contact_id') IS NOT DISTINCT FROM (to_jsonb(OLD) - 'contact_id') THEN
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Contact consent evidence is append-only';
         END;
         $$;


--
-- Name: reject_contact_interaction_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_contact_interaction_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_merge', true) = 'on'
               AND (to_jsonb(NEW) - 'contact_id') IS NOT DISTINCT FROM (to_jsonb(OLD) - 'contact_id') THEN
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            IF TG_OP = 'UPDATE' THEN
                IF OLD.summary IS NOT NULL AND NEW.summary IS NULL
                    AND (to_jsonb(OLD) - ARRAY['summary', 'summary_cleared_by_id'])
                        = (to_jsonb(NEW) - ARRAY['summary', 'summary_cleared_by_id'])
                    AND EXISTS (
                        SELECT 1 FROM contact_consents
                        WHERE firm_id = OLD.firm_id AND contact_id = OLD.contact_id
                            AND id = NEW.summary_cleared_by_id
                            AND purpose = 'service_sensitive_data' AND disposition = 'cleared'
                            AND xmin = NEW.xmin
                            AND id::text = current_setting('actaz.contact_interaction_revocation', true)
                    )
                THEN
                    RETURN NEW;
                END IF;
            END IF;
            RAISE EXCEPTION 'Contact interactions are append-only';
         END;
         $$;


--
-- Name: reject_data_subject_request_event_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_data_subject_request_event_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
             IF current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.crm_erasure', true) = 'on'
                OR current_setting('actaz.lgpd_key_rotation', true) = 'on' THEN
                 IF TG_OP = 'DELETE' THEN
                     RETURN OLD;
                 END IF;
                 RETURN NEW;
             END IF;
             RAISE EXCEPTION 'data_subject_request_events is append-only';
         END;
         $$;


--
-- Name: reject_document_template_history_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_document_template_history_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            RAISE EXCEPTION 'document template history is append-only';
         END;
         $$;


--
-- Name: reject_portal_audit_log_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_portal_audit_log_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
             IF current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.crm_erasure', true) = 'on'
                OR current_setting('actaz.portal_key_rotation', true) = 'on' THEN
                 IF TG_OP = 'DELETE' THEN
                     RETURN OLD;
                 END IF;
                 RETURN NEW;
             END IF;
             RAISE EXCEPTION 'portal_audit_logs is append-only';
         END;
         $$;


--
-- Name: reject_security_incident_event_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_security_incident_event_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'security_incident_events is append-only';
        END;
        $$;


--
-- Name: reject_signature_event_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_signature_event_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP = 'UPDATE' THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'signature_events is append-only';
        END;
        $$;


--
-- Name: reject_tax_confirmation_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_tax_confirmation_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF TG_OP = 'UPDATE'
               AND OLD.confirmed_by_user_id IS NOT NULL AND NEW.confirmed_by_user_id IS NULL
               AND (to_jsonb(NEW) - 'confirmed_by_user_id' - 'confirmed_by_pseudonym')
                   = (to_jsonb(OLD) - 'confirmed_by_user_id' - 'confirmed_by_pseudonym') THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'tax_period_confirmations is append-only';
        END;
        $$;


--
-- Name: reject_vault_disposal_term_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_vault_disposal_term_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_disposal_terms is append-only';
        END;
        $$;


--
-- Name: reject_vault_document_version_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_vault_document_version_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_document_versions is immutable';
        END;
        $$;


--
-- Name: reject_vault_lifecycle_log_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reject_vault_lifecycle_log_mutation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_document_lifecycle_logs is append-only';
        END;
        $$;


--
-- Name: release_case_expense_invoice_item(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.release_case_expense_invoice_item() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.kind='despesa' THEN
                    PERFORM set_config('actaz.case_expense_invoice','on',true);
                    UPDATE case_expenses SET invoice_id=NULL WHERE firm_id=OLD.firm_id AND id=OLD.case_expense_id AND invoice_id=OLD.invoice_id;
                    PERFORM set_config('actaz.case_expense_invoice','off',true);
                END IF;
                RETURN OLD;
            END; $$;


--
-- Name: release_case_expense_invoice_reservations(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.release_case_expense_invoice_reservations() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.status='emitida' AND NEW.status='cancelada' THEN
                    PERFORM set_config('actaz.case_expense_invoice','on',true);
                    UPDATE case_expenses SET invoice_id=NULL WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id;
                    PERFORM set_config('actaz.case_expense_invoice','off',true);
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: release_client_fund_expense_reservations(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.release_client_fund_expense_reservations() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE expense_link RECORD;
            BEGIN
                PERFORM set_config('actaz.case_expense_state','on',true);
                PERFORM set_config('actaz.case_expense_client_fund','on',true);
                FOR expense_link IN SELECT expense_id FROM client_fund_statement_expenses
                    WHERE firm_id=NEW.firm_id AND statement_id=NEW.statement_id ORDER BY expense_id
                LOOP
                    UPDATE case_expenses SET client_fund_statement_id=NULL
                        WHERE firm_id=NEW.firm_id AND id=expense_link.expense_id AND client_fund_statement_id=NEW.statement_id;
                END LOOP;
                PERFORM set_config('actaz.case_expense_client_fund','off',true);
                PERFORM set_config('actaz.case_expense_state','off',true);
                RETURN NEW;
            END $$;


--
-- Name: release_invoice_entries_after_cancellation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.release_invoice_entries_after_cancellation() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                IF OLD.status='emitida' AND NEW.status='cancelada' THEN
                    PERFORM set_config('actaz.invoice_cancel','on',true);
                    UPDATE invoice_items SET reservation_active=FALSE WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND reservation_active;
                    UPDATE time_entries SET status='aprovado',invoice_id=NULL WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND status='faturado';
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: release_invoice_expense_title_links(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.release_invoice_expense_title_links() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE link RECORD;
            BEGIN
                IF OLD.status='rascunho' AND NEW.status='emitida' THEN
                    FOR link IN SELECT ii.case_expense_id,ii.amount_cents FROM invoice_items ii
                        WHERE ii.firm_id=NEW.firm_id AND ii.invoice_id=NEW.id AND ii.kind='despesa' ORDER BY ii.case_expense_id
                    LOOP
                        INSERT INTO case_expense_title_links(firm_id,expense_id,title_id,allocation_cents,active)
                        VALUES(NEW.firm_id,link.case_expense_id,NEW.expense_receivable_title_id,link.amount_cents,TRUE);
                    END LOOP;
                    PERFORM set_config('actaz.case_expense_state','on',true);
                    UPDATE case_expenses SET status='em_reembolso',updated_at=now()
                        WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND status='registrada';
                    PERFORM set_config('actaz.case_expense_state','off',true);
                END IF;
                RETURN NEW;
            END; $$;


--
-- Name: sealed_case_views_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sealed_case_views_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    today date := (now() AT TIME ZONE 'America/Sao_Paulo')::date;
    cutoff date := ((now() AT TIME ZONE 'America/Sao_Paulo')::date - interval '5 years')::date;
BEGIN
    IF coalesce(current_setting('actaz.erasure', true), '') <> 'on' THEN
        RAISE EXCEPTION 'sealed_case_views is append-only';
    END IF;

    IF TG_OP = 'UPDATE' THEN
        IF OLD.user_pseudonym IS NULL
           AND NEW.user_pseudonym LIKE 'usuario\_removido\_%'
           AND NEW.user_id IS NULL
           AND NEW.id = OLD.id
           AND NEW.firm_id = OLD.firm_id
           AND NEW.legal_case_id = OLD.legal_case_id
           AND NEW.surface = OLD.surface
           AND NEW.viewed_at = OLD.viewed_at THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'sealed_case_views: only the pseudonymization of a removed user may change a row';
    END IF;

    -- `viewed_at` is a UTC `timestamp without time zone`.
    -- DELETE: only expired rows (5 years after the view, or after the case's final archiving, whichever is later).
    IF to_char(today, 'MM-DD') = '03-01' AND to_char(cutoff - 1, 'MM-DD') = '02-29' THEN
        cutoff := cutoff - 1;
    ELSIF to_char(today, 'MM-DD') = '02-29' THEN
        cutoff := cutoff + 1;
    END IF;
    IF (OLD.viewed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < cutoff
       AND NOT EXISTS (
           SELECT 1 FROM legal_cases c
           WHERE c.id = OLD.legal_case_id
             AND NOT (c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < cutoff)
       ) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'sealed_case_views: row % is still within its retention period (today %)', OLD.id, today;
END $$;


--
-- Name: seed_case_fee_categories(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_case_fee_categories() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                INSERT INTO finance_categories(firm_id,code,name,nature) VALUES
                    (NEW.id,'sucumbencia_pendente_rateio','Sucumbência pendente de rateio','passivo_terceiros'),
                    (NEW.id,'sucumbencia_devida_advogado','Sucumbência devida ao advogado','passivo_terceiros')
                ON CONFLICT (firm_id,code) DO NOTHING;
                RETURN NEW;
            END;
        $$;


--
-- Name: seed_finance_categories(bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_finance_categories(target_firm bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
            BEGIN
                INSERT INTO finance_categories (firm_id, code, name, nature) VALUES
                    (target_firm,'honorarios_contratuais','Honorários contratuais','receita'),
                    (target_firm,'honorarios_exito','Honorários de êxito','receita'),
                    (target_firm,'honorarios_sucumbencia','Honorários de sucumbência','receita'),
                    (target_firm,'reembolso_despesas','Reembolso de despesas','receita'),
                    (target_firm,'aluguel','Aluguel','despesa'),
                    (target_firm,'salarios','Salários','despesa'),
                    (target_firm,'impostos','Impostos','despesa'),
                    (target_firm,'software','Software','despesa'),
                    (target_firm,'custas_adiantadas','Custas adiantadas','despesa'),
                    (target_firm,'valores_terceiros','Valores de terceiros a repassar','passivo_terceiros'),
                    (target_firm,'pro_labore','Pró-labore','retirada_socio'),
                    (target_firm,'distribuicao_lucros','Distribuição de lucros','retirada_socio'),
                    (target_firm,'adiantamento_distribuicao_lucros','Adiantamento de distribuição de lucros','retirada_socio'),
                    (target_firm,'transferencia_contas','Transferência entre contas','transferencia'),
                    (target_firm,'despesa_pessoal','Despesa pessoal','despesa_pessoal')
                ON CONFLICT (firm_id, code) DO NOTHING;
            END;
        $$;


--
-- Name: seed_firm_finance_categories(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_firm_finance_categories() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN PERFORM seed_finance_categories(NEW.id); RETURN NEW; END;
        $$;


--
-- Name: seed_firm_funnel(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_firm_funnel() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            INSERT INTO funnel_stages (firm_id, name, position, kind, lawyer_only) VALUES
                (NEW.id, 'Novo', 0, 'open', FALSE),
                (NEW.id, 'Triagem', 1, 'open', FALSE),
                (NEW.id, 'Reunião', 2, 'open', FALSE),
                (NEW.id, 'Proposta enviada', 3, 'open', TRUE),
                (NEW.id, 'Ganho', 4, 'won', TRUE),
                (NEW.id, 'Perdido', 5, 'lost', TRUE);
            RETURN NEW;
         END;
         $$;


--
-- Name: seed_firm_tax_profile(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_firm_tax_profile() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                INSERT INTO firm_tax_profiles (firm_id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
                RETURN NEW;
            END;
        $$;


--
-- Name: seed_payment_fee_category(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_payment_fee_category() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                INSERT INTO finance_categories(firm_id,code,name,nature)
                VALUES(NEW.id,'tarifas_bancarias','Tarifas bancárias','despesa')
                ON CONFLICT(firm_id,code) DO NOTHING;
                RETURN NEW;
            END;
        $$;


--
-- Name: seed_rate_bands(bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.seed_rate_bands(target_firm bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
            BEGIN
                INSERT INTO rate_bands (firm_id, code, name) VALUES
                    (target_firm, 'socio', 'Sócio'),
                    (target_firm, 'associado_senior', 'Associado sênior'),
                    (target_firm, 'associado_pleno', 'Associado pleno'),
                    (target_firm, 'associado_junior', 'Associado júnior'),
                    (target_firm, 'estagiario', 'Estagiário'),
                    (target_firm, 'paralegal', 'Paralegal')
                ON CONFLICT (firm_id, code) DO NOTHING;
            END;
        $$;


--
-- Name: set_signature_request_closed_at(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.set_signature_request_closed_at() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF NEW.status IN ('signed', 'refused', 'cancelled', 'failed') AND NEW.closed_at IS NULL THEN
                NEW.closed_at := now();
            END IF;
            RETURN NEW;
        END;
        $$;


--
-- Name: sync_follow_up_responsible(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sync_follow_up_responsible() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
         BEGIN
            UPDATE follow_ups
                SET responsible_member_id = NEW.responsible_member_id, updated_at = CURRENT_TIMESTAMP
                WHERE firm_id = NEW.firm_id AND opportunity_id = NEW.id AND status IN ('pending', 'due');
            RETURN NEW;
         END;
         $$;


--
-- Name: validate_client_fund_receipt_reversal(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_client_fund_receipt_reversal() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE receipt_entry BIGINT; receipt_amount BIGINT;
            BEGIN
                SELECT entry_id,gross_cents INTO receipt_entry,receipt_amount
                FROM client_fund_receipts WHERE firm_id=NEW.firm_id AND id=NEW.receipt_id FOR UPDATE;
                IF receipt_entry IS NULL THEN RAISE EXCEPTION 'client fund receipt not found'; END IF;
                IF EXISTS (
                    SELECT 1 FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=NEW.firm_id AND i.receipt_id=NEW.receipt_id
                      AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals sr
                          WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)
                ) THEN RAISE EXCEPTION 'reverse active client fund statements before reversing the receipt'; END IF;
                IF NOT EXISTS (
                    SELECT 1 FROM finance_entries e WHERE e.firm_id=NEW.firm_id AND e.id=NEW.reversal_entry_id
                      AND e.reverses_entry_id=receipt_entry AND e.amount_cents=receipt_amount AND e.direction='saida'
                ) THEN RAISE EXCEPTION 'receipt reversal must reverse its original liability entry'; END IF;
                RETURN NEW;
            END $$;


--
-- Name: validate_finance_reversal_group(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_finance_reversal_group() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE original_group UUID; original_legs BIGINT; reversal_legs BIGINT;
                    linked_reversals BIGINT; distinct_originals BIGINT; distinct_original_groups BIGINT;
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT transfer_group_id INTO original_group FROM finance_entries
                    WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id;
                    IF original_group IS NOT NULL AND NEW.transfer_group_id IS NULL THEN
                        RAISE EXCEPTION 'reversed transfer legs must share a reversal group';
                    END IF;
                END IF;
                IF NEW.transfer_group_id IS NULL OR NOT EXISTS (
                    SELECT 1 FROM finance_entries r WHERE r.firm_id = NEW.firm_id
                        AND r.transfer_group_id = NEW.transfer_group_id AND r.reverses_entry_id IS NOT NULL
                ) THEN
                    RETURN NULL;
                END IF;
                SELECT count(*), count(r.reverses_entry_id), count(DISTINCT r.reverses_entry_id),
                    count(DISTINCT o.transfer_group_id), min(o.transfer_group_id::text)::uuid
                INTO reversal_legs, linked_reversals, distinct_originals, distinct_original_groups, original_group
                FROM finance_entries r
                LEFT JOIN finance_entries o ON o.firm_id = r.firm_id AND o.id = r.reverses_entry_id
                WHERE r.firm_id = NEW.firm_id AND r.transfer_group_id = NEW.transfer_group_id;
                IF reversal_legs <> 2 OR linked_reversals <> 2 OR distinct_originals <> 2
                   OR distinct_original_groups <> 1 OR original_group IS NULL THEN
                    RAISE EXCEPTION 'a reversal group must contain exactly both legs of one original transfer';
                END IF;
                SELECT count(*) INTO original_legs FROM finance_entries
                WHERE firm_id = NEW.firm_id AND transfer_group_id = original_group;
                IF original_legs <> 2 THEN
                    RAISE EXCEPTION 'a reversal group must mirror exactly one original transfer';
                END IF;
                RETURN NULL;
            END;
        $$;


--
-- Name: validate_finance_transfer_group(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_finance_transfer_group() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            DECLARE linked_count BIGINT; account_count BIGINT; entries_in BIGINT; entries_out BIGINT;
            BEGIN
                IF NEW.transfer_group_id IS NOT NULL THEN
                    SELECT count(*), count(DISTINCT account_id), count(*) FILTER (WHERE direction = 'entrada'),
                        count(*) FILTER (WHERE direction = 'saida')
                    INTO linked_count, account_count, entries_in, entries_out
                    FROM finance_entries WHERE firm_id = NEW.firm_id AND transfer_group_id = NEW.transfer_group_id;
                    IF linked_count <> 2 OR account_count <> 2 OR entries_in <> 1 OR entries_out <> 1
                       OR (SELECT min(amount_cents) <> max(amount_cents) FROM finance_entries
                           WHERE firm_id = NEW.firm_id AND transfer_group_id = NEW.transfer_group_id) THEN
                        RAISE EXCEPTION 'transfer group must contain two equal opposite entries on different accounts';
                    END IF;
                END IF;
                RETURN NULL;
            END;
        $$;


--
-- Name: vault_access_logs_append_only(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.vault_access_logs_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN RAISE EXCEPTION 'vault access logs are append-only'; END;
        $$;


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: access_reviews; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.access_reviews (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    reviewed_by_user_id bigint NOT NULL,
    reviewed_at timestamp with time zone DEFAULT now() NOT NULL,
    member_count integer NOT NULL,
    dormant_count integer NOT NULL,
    over_privileged_count integer NOT NULL,
    notes text
);


--
-- Name: access_reviews_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.access_reviews_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: access_reviews_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.access_reviews_id_seq OWNED BY public.access_reviews.id;


--
-- Name: activity_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.activity_log (
    id bigint NOT NULL,
    firm_id bigint,
    user_id bigint,
    action character varying(255) NOT NULL,
    subject_type character varying(255),
    subject_id bigint,
    metadata json DEFAULT '{}'::json NOT NULL,
    created_at timestamp(6) without time zone NOT NULL,
    subject_key text
);


--
-- Name: activity_log_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.activity_log_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: activity_log_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.activity_log_id_seq OWNED BY public.activity_log.id;


--
-- Name: agent_messages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_messages (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    session_id bigint NOT NULL,
    run_id bigint NOT NULL,
    subtask_id bigint,
    role text NOT NULL,
    content_encrypted text NOT NULL,
    provider text,
    model text,
    finish_reason text,
    input_tokens bigint,
    output_tokens bigint,
    thought_tokens bigint,
    total_tokens bigint,
    request_id text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    tier text,
    latency_ms bigint,
    attachments_json text,
    requested_tier text,
    routing_purpose text,
    routing_reason_code text,
    routing_capped boolean DEFAULT false NOT NULL,
    routing_degraded boolean DEFAULT false NOT NULL,
    routing_escalated boolean DEFAULT false NOT NULL,
    fallback_used boolean DEFAULT false NOT NULL,
    CONSTRAINT agent_messages_role_check CHECK ((role = ANY (ARRAY['user'::text, 'classifier'::text, 'orchestrator'::text, 'subagent'::text, 'synthesiser'::text])))
);


--
-- Name: agent_messages_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_messages_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_messages_id_seq OWNED BY public.agent_messages.id;


--
-- Name: agent_plan_revisions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_plan_revisions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    run_id bigint NOT NULL,
    user_id bigint NOT NULL,
    revision bigint NOT NULL,
    action text NOT NULL,
    before_plan_encrypted text,
    after_plan_encrypted text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT agent_plan_revisions_action_check CHECK ((action = ANY (ARRAY['planned'::text, 'edited'::text, 'approved'::text, 'cancelled'::text])))
);


--
-- Name: agent_plan_revisions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_plan_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_plan_revisions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_plan_revisions_id_seq OWNED BY public.agent_plan_revisions.id;


--
-- Name: agent_proposals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_proposals (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    session_id bigint NOT NULL,
    run_id bigint NOT NULL,
    subtask_id bigint NOT NULL,
    legal_case_id bigint,
    agent_type text NOT NULL,
    kind text NOT NULL,
    status text DEFAULT 'pending'::text NOT NULL,
    title_encrypted text NOT NULL,
    payload_encrypted text NOT NULL,
    decided_by_id bigint,
    decided_at timestamp with time zone,
    executed_record_type text,
    executed_record_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    payload_hash character(64),
    CONSTRAINT agent_proposals_agent_type_check CHECK ((agent_type = ANY (ARRAY['processo'::text, 'prazos'::text, 'financeiro'::text, 'documentos'::text]))),
    CONSTRAINT agent_proposals_kind_check CHECK ((kind = ANY (ARRAY['create_task'::text, 'save_vault_draft'::text, 'propose_memory'::text, 'importar_arquivo_externo'::text]))),
    CONSTRAINT agent_proposals_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'approved'::text, 'rejected'::text])))
);


--
-- Name: agent_proposals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_proposals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_proposals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_proposals_id_seq OWNED BY public.agent_proposals.id;


--
-- Name: agent_run_attachments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_run_attachments (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    session_id bigint NOT NULL,
    run_id bigint NOT NULL,
    vault_document_id bigint NOT NULL,
    mime_type text NOT NULL,
    size_bytes bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT agent_run_attachments_size_bytes_check CHECK (((size_bytes >= 1) AND (size_bytes <= 10485760)))
);


--
-- Name: agent_run_attachments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_run_attachments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_run_attachments_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_run_attachments_id_seq OWNED BY public.agent_run_attachments.id;


--
-- Name: agent_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_runs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    session_id bigint NOT NULL,
    user_id bigint NOT NULL,
    legal_case_id bigint,
    status text NOT NULL,
    prompt_encrypted text NOT NULL,
    plan_json_encrypted text,
    answer_encrypted text,
    citations_json_encrypted text,
    error_code text,
    token_budget bigint NOT NULL,
    tokens_used bigint DEFAULT 0 NOT NULL,
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    plan_revision bigint DEFAULT 0 NOT NULL,
    plan_approved_by_id bigint,
    plan_approved_at timestamp with time zone,
    plan_auto_approved boolean DEFAULT false NOT NULL,
    plan_cancelled_by_id bigint,
    plan_cancelled_at timestamp with time zone,
    routing_mode text DEFAULT 'automatico'::text NOT NULL,
    CONSTRAINT agent_runs_status_check CHECK ((status = ANY (ARRAY['queued'::text, 'aguardando_aprovacao'::text, 'running'::text, 'completed'::text, 'partial'::text, 'failed'::text, 'cancelled'::text])))
);


--
-- Name: agent_runs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_runs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_runs_id_seq OWNED BY public.agent_runs.id;


--
-- Name: agent_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_sessions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    legal_case_id bigint,
    title_encrypted text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: agent_sessions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_sessions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_sessions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_sessions_id_seq OWNED BY public.agent_sessions.id;


--
-- Name: agent_subtasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_subtasks (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    run_id bigint NOT NULL,
    agent_type text NOT NULL,
    status text NOT NULL,
    objective_encrypted text NOT NULL,
    output_encrypted text,
    error_message text,
    steps_used integer DEFAULT 0 NOT NULL,
    tokens_used bigint DEFAULT 0 NOT NULL,
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT agent_subtasks_agent_type_check CHECK ((agent_type = ANY (ARRAY['processo'::text, 'prazos'::text, 'financeiro'::text, 'documentos'::text]))),
    CONSTRAINT agent_subtasks_status_check CHECK ((status = ANY (ARRAY['queued'::text, 'running'::text, 'done'::text, 'failed'::text])))
);


--
-- Name: agent_subtasks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_subtasks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_subtasks_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_subtasks_id_seq OWNED BY public.agent_subtasks.id;


--
-- Name: agent_tool_call_cases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_tool_call_cases (
    firm_id bigint NOT NULL,
    tool_call_id bigint NOT NULL,
    run_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: agent_tool_call_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_tool_call_sources (
    firm_id bigint NOT NULL,
    tool_call_id bigint NOT NULL,
    run_id bigint NOT NULL,
    source_type text NOT NULL,
    source_id bigint NOT NULL,
    legal_case_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT agent_tool_call_sources_source_type_check CHECK ((source_type = ANY (ARRAY['vault_document'::text, 'legal_case'::text, 'publication'::text, 'firm_memory'::text])))
);


--
-- Name: agent_tool_calls; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.agent_tool_calls (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    run_id bigint NOT NULL,
    subtask_id bigint NOT NULL,
    tool_name text NOT NULL,
    argument_ids_json text NOT NULL,
    outcome text NOT NULL,
    result_encrypted text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    cited_refs_json text,
    CONSTRAINT agent_tool_calls_outcome_check CHECK ((outcome = ANY (ARRAY['ok'::text, 'not_found'::text, 'denied'::text, 'sealed_placeholder'::text, 'error'::text])))
);


--
-- Name: agent_tool_calls_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.agent_tool_calls_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: agent_tool_calls_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.agent_tool_calls_id_seq OWNED BY public.agent_tool_calls.id;


--
-- Name: ai_usage_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ai_usage_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    purpose text NOT NULL,
    tier text NOT NULL,
    model text,
    total_tokens bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ai_usage_events_total_tokens_check CHECK ((total_tokens >= 0))
);


--
-- Name: ai_usage_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.ai_usage_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: ai_usage_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.ai_usage_events_id_seq OWNED BY public.ai_usage_events.id;


--
-- Name: appointments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.appointments (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint,
    responsible_user_id bigint,
    created_by_id bigint,
    area character varying(255) NOT NULL,
    title character varying(255) NOT NULL,
    starts_at timestamp(6) without time zone NOT NULL,
    ends_at timestamp(6) without time zone NOT NULL,
    all_day boolean DEFAULT false NOT NULL,
    location character varying(500),
    notes text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: appointments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.appointments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: appointments_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.appointments_id_seq OWNED BY public.appointments.id;


--
-- Name: bank_reconciliation_matches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.bank_reconciliation_matches (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    account_id bigint NOT NULL,
    line_id bigint NOT NULL,
    entry_id bigint NOT NULL,
    matched_by bigint NOT NULL,
    matched_at timestamp with time zone DEFAULT now() NOT NULL,
    unmatched_by bigint,
    unmatched_at timestamp with time zone,
    CONSTRAINT bank_reconciliation_matches_check CHECK (((unmatched_by IS NULL) = (unmatched_at IS NULL)))
);


--
-- Name: bank_reconciliation_matches_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.bank_reconciliation_matches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: bank_reconciliation_matches_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.bank_reconciliation_matches_id_seq OWNED BY public.bank_reconciliation_matches.id;


--
-- Name: bank_statement_imports; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.bank_statement_imports (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    account_id bigint NOT NULL,
    period_from date NOT NULL,
    period_to date NOT NULL,
    file_kind text NOT NULL,
    line_count integer NOT NULL,
    closing_balance_cents bigint,
    closing_balance_date date,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT bank_statement_imports_check CHECK ((period_from <= period_to)),
    CONSTRAINT bank_statement_imports_check1 CHECK (((closing_balance_cents IS NULL) = (closing_balance_date IS NULL))),
    CONSTRAINT bank_statement_imports_file_kind_check CHECK ((file_kind = ANY (ARRAY['ofx_sgml'::text, 'ofx_xml'::text, 'csv'::text]))),
    CONSTRAINT bank_statement_imports_line_count_check CHECK (((line_count >= 1) AND (line_count <= 5000)))
);


--
-- Name: bank_statement_imports_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.bank_statement_imports_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: bank_statement_imports_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.bank_statement_imports_id_seq OWNED BY public.bank_statement_imports.id;


--
-- Name: bank_statement_lines; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.bank_statement_lines (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    import_id bigint NOT NULL,
    account_id bigint NOT NULL,
    posted_on date NOT NULL,
    amount_cents bigint NOT NULL,
    bank_txn_id text NOT NULL,
    memo_encrypted text NOT NULL,
    status text DEFAULT 'pendente'::text NOT NULL,
    ignored_reason character varying(160),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT bank_statement_lines_amount_cents_check CHECK ((amount_cents <> 0)),
    CONSTRAINT bank_statement_lines_bank_txn_id_check CHECK (((length(bank_txn_id) >= 1) AND (length(bank_txn_id) <= 255))),
    CONSTRAINT bank_statement_lines_check CHECK (((status = 'ignorado'::text) = (ignored_reason IS NOT NULL))),
    CONSTRAINT bank_statement_lines_ignored_reason_check CHECK (((ignored_reason IS NULL) OR ((length(btrim((ignored_reason)::text)) >= 1) AND (length(btrim((ignored_reason)::text)) <= 160)))),
    CONSTRAINT bank_statement_lines_status_check CHECK ((status = ANY (ARRAY['pendente'::text, 'conciliado'::text, 'ignorado'::text])))
);


--
-- Name: bank_statement_lines_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.bank_statement_lines_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: bank_statement_lines_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.bank_statement_lines_id_seq OWNED BY public.bank_statement_lines.id;


--
-- Name: break_glass_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.break_glass_requests (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    requester_user_id bigint NOT NULL,
    justification_encrypted text NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    decided_by_user_id bigint,
    decided_at timestamp with time zone,
    decision_note_encrypted text,
    expires_at timestamp with time zone,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT break_glass_requests_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'approved'::character varying, 'rejected'::character varying, 'expired'::character varying, 'revoked'::character varying])::text[])))
);


--
-- Name: break_glass_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.break_glass_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: break_glass_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.break_glass_requests_id_seq OWNED BY public.break_glass_requests.id;


--
-- Name: cache; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cache (
    key character varying(255) NOT NULL,
    value text NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);


--
-- Name: cache_locks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cache_locks (
    key character varying(255) NOT NULL,
    owner character varying(255) NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);


--
-- Name: caderno_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.caderno_runs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    tribunal character varying(20) NOT NULL,
    caderno_date date NOT NULL,
    caderno_version integer,
    status character varying(20) NOT NULL,
    items_scanned bigint DEFAULT 0 NOT NULL,
    items_matched integer DEFAULT 0 NOT NULL,
    matched_by_cnj integer DEFAULT 0 NOT NULL,
    matched_by_oab integer DEFAULT 0 NOT NULL,
    items_already_imported integer DEFAULT 0 NOT NULL,
    items_missed integer DEFAULT 0 NOT NULL,
    bytes bigint DEFAULT 0 NOT NULL,
    duration_ms bigint DEFAULT 0 NOT NULL,
    hash_ok boolean,
    error character varying(255),
    started_at timestamp(6) without time zone NOT NULL,
    finished_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: caderno_runs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.caderno_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: caderno_runs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.caderno_runs_id_seq OWNED BY public.caderno_runs.id;


--
-- Name: calendar_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.calendar_entries (
    id bigint NOT NULL,
    entry_key character varying(36) NOT NULL,
    revision integer NOT NULL,
    is_current boolean DEFAULT true NOT NULL,
    firm_id bigint,
    scope character varying(20) NOT NULL,
    segment integer,
    court_id bigint,
    court_unit_id bigint,
    applies_to character varying(20) NOT NULL,
    entry_type character varying(30) NOT NULL,
    starts_on date NOT NULL,
    ends_on date NOT NULL,
    starts_at timestamp(6) without time zone,
    ends_at timestamp(6) without time zone,
    title character varying(500) NOT NULL,
    legal_basis character varying(500) NOT NULL,
    source_url character varying(1000),
    status character varying(20) NOT NULL,
    change_reason text,
    created_by_id bigint,
    import_source character varying(40),
    import_external_id text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    outage_daytime_minutes integer,
    outage_late_night boolean,
    outage_extension_granted boolean,
    civil_holiday boolean
);


--
-- Name: calendar_entries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.calendar_entries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: calendar_entries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.calendar_entries_id_seq OWNED BY public.calendar_entries.id;


--
-- Name: case_billing_configs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_billing_configs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    billing_mode text DEFAULT 'por_hora'::text NOT NULL,
    blended_rate_cents bigint,
    mask_rates boolean DEFAULT false NOT NULL,
    CONSTRAINT case_billing_configs_billing_mode_check CHECK ((billing_mode = ANY (ARRAY['por_hora'::text, 'fixo'::text, 'mensal'::text, 'blended'::text]))),
    CONSTRAINT case_billing_configs_blended_rate_cents_check CHECK (((blended_rate_cents IS NULL) OR ((blended_rate_cents >= 0) AND (blended_rate_cents <= '1000000000000'::bigint)))),
    CONSTRAINT case_billing_configs_check CHECK (((billing_mode = 'blended'::text) = (blended_rate_cents IS NOT NULL)))
);


--
-- Name: case_billing_configs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_billing_configs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_billing_configs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_billing_configs_id_seq OWNED BY public.case_billing_configs.id;


--
-- Name: case_expense_opponent_reimbursements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_opponent_reimbursements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    account_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    firm_cents bigint NOT NULL,
    client_cents bigint NOT NULL,
    received_on date NOT NULL,
    firm_entry_id bigint,
    client_entry_id bigint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_expense_opponent_reimbursements_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_expense_opponent_reimbursements_check CHECK (((firm_cents + client_cents) = amount_cents)),
    CONSTRAINT case_expense_opponent_reimbursements_check1 CHECK (((firm_cents = 0) = (firm_entry_id IS NULL))),
    CONSTRAINT case_expense_opponent_reimbursements_check2 CHECK (((client_cents = 0) = (client_entry_id IS NULL))),
    CONSTRAINT case_expense_opponent_reimbursements_client_cents_check CHECK ((client_cents >= 0)),
    CONSTRAINT case_expense_opponent_reimbursements_firm_cents_check CHECK ((firm_cents >= 0))
);


--
-- Name: case_expense_opponent_reimbursements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_expense_opponent_reimbursements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_expense_opponent_reimbursements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_expense_opponent_reimbursements_id_seq OWNED BY public.case_expense_opponent_reimbursements.id;


--
-- Name: case_expense_payment_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_payment_links (
    firm_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    entry_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: case_expense_receipt_deletion_outbox; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_receipt_deletion_outbox (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    storage_key text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    available_at timestamp with time zone DEFAULT now() NOT NULL,
    locked_until timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_expense_receipt_deletion_outbox_attempts_check CHECK ((attempts >= 0))
);


--
-- Name: case_expense_receipt_deletion_outbox_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_expense_receipt_deletion_outbox_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_expense_receipt_deletion_outbox_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_expense_receipt_deletion_outbox_id_seq OWNED BY public.case_expense_receipt_deletion_outbox.id;


--
-- Name: case_expense_receipts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_receipts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    storage_key text NOT NULL,
    sha256 character(64) NOT NULL,
    size_bytes bigint NOT NULL,
    mime_type text NOT NULL,
    original_name_encrypted text NOT NULL,
    data_key_encrypted text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_expense_receipts_mime_type_check CHECK ((mime_type = ANY (ARRAY['application/pdf'::text, 'image/jpeg'::text, 'image/png'::text]))),
    CONSTRAINT case_expense_receipts_sha256_check CHECK ((sha256 ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT case_expense_receipts_size_bytes_check CHECK (((size_bytes >= 1) AND (size_bytes <= 10485760)))
);


--
-- Name: case_expense_receipts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_expense_receipts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_expense_receipts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_expense_receipts_id_seq OWNED BY public.case_expense_receipts.id;


--
-- Name: case_expense_settlement_allocations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_settlement_allocations (
    firm_id bigint NOT NULL,
    settlement_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    title_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    source text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_expense_settlement_allocations_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_expense_settlement_allocations_source_check CHECK ((source = ANY (ARRAY['client'::text, 'opposing_party'::text])))
);


--
-- Name: case_expense_title_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expense_title_links (
    firm_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    title_id bigint NOT NULL,
    allocation_cents bigint NOT NULL,
    active boolean DEFAULT true NOT NULL,
    CONSTRAINT case_expense_title_links_allocation_cents_check CHECK ((allocation_cents > 0))
);


--
-- Name: case_expenses; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_expenses (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    incurred_on date NOT NULL,
    amount_cents bigint NOT NULL,
    category_id bigint NOT NULL,
    description_encrypted text NOT NULL,
    supplier_encrypted text,
    reimbursable boolean DEFAULT false NOT NULL,
    funding_state text NOT NULL,
    status text DEFAULT 'registrada'::text NOT NULL,
    paid_on date,
    cancellation_reason_encrypted text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    invoice_id bigint,
    client_fund_statement_id bigint,
    CONSTRAINT case_expenses_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_expenses_check CHECK (((status = 'cancelada'::text) = (cancellation_reason_encrypted IS NOT NULL))),
    CONSTRAINT case_expenses_check1 CHECK (((status <> 'em_reembolso'::text) OR reimbursable)),
    CONSTRAINT case_expenses_check2 CHECK (((status <> 'em_reembolso'::text) OR (funding_state = 'adiantada_escritorio_pendente'::text))),
    CONSTRAINT case_expenses_check3 CHECK (((funding_state = 'paga_pelo_cliente'::text) OR (paid_on IS NOT NULL))),
    CONSTRAINT case_expenses_funding_state_check CHECK ((funding_state = ANY (ARRAY['paga_pelo_cliente'::text, 'adiantada_escritorio_pendente'::text, 'adiantada_escritorio_ja_reembolsada'::text]))),
    CONSTRAINT case_expenses_status_check CHECK ((status = ANY (ARRAY['registrada'::text, 'em_reembolso'::text, 'reembolsada'::text, 'cancelada'::text])))
);


--
-- Name: case_expenses_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_expenses_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_expenses_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_expenses_id_seq OWNED BY public.case_expenses.id;


--
-- Name: case_fee_agreements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_agreements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    client_contact_id bigint,
    version integer NOT NULL,
    supersedes_id bigint,
    fee_kind text NOT NULL,
    amount_cents bigint,
    success_bps integer,
    minimum_cents bigint,
    hourly_config_id bigint,
    contract_reference_encrypted text,
    contract_reference_date date,
    contract_filed_on date,
    retention_clause_encrypted text,
    effective_on date NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_fee_agreements_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_fee_agreements_check CHECK ((((fee_kind = 'exito'::text) AND (success_bps IS NOT NULL) AND (amount_cents IS NULL)) OR ((fee_kind = ANY (ARRAY['contratual_fixo'::text, 'contratual_mensal'::text])) AND (amount_cents IS NOT NULL) AND (success_bps IS NULL)) OR ((fee_kind = 'hora'::text) AND (amount_cents IS NULL) AND (success_bps IS NULL)))),
    CONSTRAINT case_fee_agreements_check1 CHECK ((((version = 1) AND (supersedes_id IS NULL)) OR ((version > 1) AND (supersedes_id IS NOT NULL)))),
    CONSTRAINT case_fee_agreements_check2 CHECK (((contract_reference_encrypted IS NULL) = (contract_reference_date IS NULL))),
    CONSTRAINT case_fee_agreements_fee_kind_check CHECK ((fee_kind = ANY (ARRAY['contratual_fixo'::text, 'contratual_mensal'::text, 'exito'::text, 'hora'::text]))),
    CONSTRAINT case_fee_agreements_minimum_cents_check CHECK ((minimum_cents > 0)),
    CONSTRAINT case_fee_agreements_success_bps_check CHECK (((success_bps >= 1) AND (success_bps <= 10000))),
    CONSTRAINT case_fee_agreements_version_check CHECK ((version > 0))
);


--
-- Name: case_fee_agreements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_agreements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_agreements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_agreements_id_seq OWNED BY public.case_fee_agreements.id;


--
-- Name: case_fee_destaque_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_destaque_requests (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    agreement_id bigint NOT NULL,
    event_id bigint NOT NULL,
    lifting_reference_encrypted text NOT NULL,
    status text DEFAULT 'rascunho'::text NOT NULL,
    ended_mandate_confirmed boolean DEFAULT false NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    issuance_already_recorded_confirmed boolean DEFAULT false NOT NULL,
    CONSTRAINT case_fee_destaque_requests_status_check CHECK ((status = ANY (ARRAY['rascunho'::text, 'pronto_para_protocolo'::text, 'protocolado'::text])))
);


--
-- Name: case_fee_destaque_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_destaque_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_destaque_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_destaque_requests_id_seq OWNED BY public.case_fee_destaque_requests.id;


--
-- Name: case_fee_distributions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_distributions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    event_id bigint NOT NULL,
    member_id bigint,
    owner_kind text NOT NULL,
    amount_cents bigint NOT NULL,
    category_code text NOT NULL,
    finance_title_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_fee_distributions_amount_cents_check CHECK ((amount_cents >= 0)),
    CONSTRAINT case_fee_distributions_check CHECK ((((owner_kind = 'firm'::text) AND (category_code = 'honorarios_sucumbencia'::text) AND (member_id IS NULL)) OR ((owner_kind = 'lawyer'::text) AND (member_id IS NOT NULL) AND (category_code = 'sucumbencia_devida_advogado'::text)) OR ((owner_kind = 'holding'::text) AND (category_code = 'sucumbencia_pendente_rateio'::text)))),
    CONSTRAINT case_fee_distributions_check1 CHECK (((finance_title_id IS NULL) OR ((owner_kind = 'lawyer'::text) AND (category_code = 'sucumbencia_devida_advogado'::text)))),
    CONSTRAINT case_fee_distributions_owner_kind_check CHECK ((owner_kind = ANY (ARRAY['firm'::text, 'lawyer'::text, 'holding'::text])))
);


--
-- Name: case_fee_distributions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_distributions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_distributions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_distributions_id_seq OWNED BY public.case_fee_distributions.id;


--
-- Name: case_fee_event_titles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_event_titles (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    event_id bigint NOT NULL,
    finance_title_id bigint NOT NULL,
    owner_kind text NOT NULL,
    member_id bigint,
    category_code text NOT NULL,
    amount_cents bigint NOT NULL,
    supersedes_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_fee_event_titles_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_fee_event_titles_check CHECK ((((owner_kind = 'firm'::text) AND (member_id IS NULL) AND (category_code = ANY (ARRAY['honorarios_sucumbencia'::text, 'honorarios_contratuais'::text, 'honorarios_exito'::text]))) OR ((owner_kind = 'lawyer'::text) AND (member_id IS NOT NULL) AND (category_code = 'sucumbencia_devida_advogado'::text)) OR ((owner_kind = 'holding'::text) AND (category_code = 'sucumbencia_pendente_rateio'::text)))),
    CONSTRAINT case_fee_event_titles_owner_kind_check CHECK ((owner_kind = ANY (ARRAY['firm'::text, 'lawyer'::text, 'holding'::text])))
);


--
-- Name: case_fee_event_titles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_event_titles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_event_titles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_event_titles_id_seq OWNED BY public.case_fee_event_titles.id;


--
-- Name: case_fee_event_transitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_event_transitions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    event_id bigint NOT NULL,
    from_stage text,
    to_stage text NOT NULL,
    transitioned_on date NOT NULL,
    evidence_reference_encrypted text,
    actor_membership_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: case_fee_event_transitions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_event_transitions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_event_transitions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_event_transitions_id_seq OWNED BY public.case_fee_event_transitions.id;


--
-- Name: case_fee_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    agreement_id bigint,
    event_kind text NOT NULL,
    amount_cents bigint NOT NULL,
    stage text DEFAULT 'previsao_condicional'::text NOT NULL,
    recognition_on date NOT NULL,
    client_contact_id bigint,
    opposing_contact_id bigint,
    responsible_membership_id bigint,
    receivable_title_id bigint,
    settlement_id bigint,
    evidence_reference_encrypted text,
    cancel_reason_encrypted text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_fee_events_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT case_fee_events_check CHECK ((((stage = 'previsao_condicional'::text) AND (receivable_title_id IS NULL) AND (settlement_id IS NULL)) OR ((stage = 'a_receber'::text) AND (receivable_title_id IS NOT NULL) AND (settlement_id IS NULL)) OR ((stage = 'receita_realizada'::text) AND (receivable_title_id IS NOT NULL) AND (settlement_id IS NOT NULL)) OR ((stage = 'cancelado'::text) AND (settlement_id IS NULL)))),
    CONSTRAINT case_fee_events_check1 CHECK (((stage = 'cancelado'::text) = (cancel_reason_encrypted IS NOT NULL))),
    CONSTRAINT case_fee_events_event_kind_check CHECK ((event_kind = ANY (ARRAY['contratual'::text, 'exito'::text, 'sucumbencia'::text]))),
    CONSTRAINT case_fee_events_stage_check CHECK ((stage = ANY (ARRAY['previsao_condicional'::text, 'a_receber'::text, 'receita_realizada'::text, 'cancelado'::text])))
);


--
-- Name: case_fee_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_events_id_seq OWNED BY public.case_fee_events.id;


--
-- Name: case_fee_reciprocal_obligations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_fee_reciprocal_obligations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    event_id bigint NOT NULL,
    client_contact_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    recorded_on date NOT NULL,
    evidence_reference_encrypted text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT case_fee_reciprocal_obligations_amount_cents_check CHECK ((amount_cents > 0))
);


--
-- Name: case_fee_reciprocal_obligations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_fee_reciprocal_obligations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_fee_reciprocal_obligations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_fee_reciprocal_obligations_id_seq OWNED BY public.case_fee_reciprocal_obligations.id;


--
-- Name: case_members; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_members (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    user_id bigint NOT NULL,
    added_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: case_members_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.case_members_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: case_members_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.case_members_id_seq OWNED BY public.case_members.id;


--
-- Name: case_rate_overrides; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.case_rate_overrides (
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    rate_band_id bigint NOT NULL,
    rate_cents bigint NOT NULL,
    CONSTRAINT case_rate_overrides_rate_cents_check CHECK (((rate_cents >= 0) AND (rate_cents <= '1000000000000'::bigint)))
);


--
-- Name: channel_capture_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_capture_entries (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    interaction_id bigint,
    channel character varying(32) NOT NULL,
    entry_point character varying(128),
    external_id character varying(191),
    whatsapp_thread_id bigint,
    portal_requirement_id bigint,
    status character varying(24) DEFAULT 'pending'::character varying NOT NULL,
    assigned_user_id bigint,
    assigned_by_user_id bigint,
    assigned_at timestamp(6) without time zone,
    handled_by_user_id bigint,
    handled_at timestamp(6) without time zone,
    potential_duplicate boolean DEFAULT false NOT NULL,
    duplicate_candidate_ids jsonb DEFAULT '[]'::jsonb NOT NULL,
    needs_human_reply boolean DEFAULT false NOT NULL,
    matched_by character varying(24),
    revision bigint DEFAULT 1 NOT NULL,
    captured_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT channel_capture_entries_channel_check CHECK (((channel)::text = ANY ((ARRAY['manual'::character varying, 'website_form'::character varying, 'website_chatbot'::character varying, 'whatsapp'::character varying, 'client_portal'::character varying])::text[]))),
    CONSTRAINT channel_capture_entries_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'handled'::character varying])::text[])))
);


--
-- Name: channel_capture_entries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.channel_capture_entries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: channel_capture_entries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.channel_capture_entries_id_seq OWNED BY public.channel_capture_entries.id;


--
-- Name: channel_capture_hourly_caps; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_capture_hourly_caps (
    firm_id bigint NOT NULL,
    channel character varying(32) NOT NULL,
    source_key character varying(128) NOT NULL,
    window_hour timestamp with time zone NOT NULL,
    created_count integer DEFAULT 0 NOT NULL,
    CONSTRAINT channel_capture_hourly_caps_channel_check CHECK (((channel)::text = ANY ((ARRAY['manual'::character varying, 'website_form'::character varying, 'website_chatbot'::character varying, 'whatsapp'::character varying, 'client_portal'::character varying])::text[]))),
    CONSTRAINT channel_capture_hourly_caps_created_count_check CHECK ((created_count >= 0))
);


--
-- Name: client_fund_bank_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_bank_details (
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    details_encrypted text NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: client_fund_critical_tasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_critical_tasks (
    firm_id bigint NOT NULL,
    receipt_id bigint NOT NULL,
    task_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: client_fund_receipt_reversals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_receipt_reversals (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    receipt_id bigint NOT NULL,
    reversal_entry_id bigint NOT NULL,
    reversed_on date NOT NULL,
    reason_encrypted text NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: client_fund_receipt_reversals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_fund_receipt_reversals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_fund_receipt_reversals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_fund_receipt_reversals_id_seq OWNED BY public.client_fund_receipt_reversals.id;


--
-- Name: client_fund_receipts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_receipts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    legal_case_id bigint,
    origin text NOT NULL,
    gross_cents bigint NOT NULL,
    cleared_on date NOT NULL,
    description_encrypted text NOT NULL,
    account_id bigint NOT NULL,
    entry_id bigint NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT client_fund_receipts_gross_cents_check CHECK ((gross_cents > 0)),
    CONSTRAINT client_fund_receipts_origin_check CHECK ((origin = ANY (ARRAY['levantamento'::text, 'acordo'::text, 'deposito'::text, 'reembolso_parte_contraria'::text, 'outro'::text])))
);


--
-- Name: client_fund_receipts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_fund_receipts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_fund_receipts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_fund_receipts_id_seq OWNED BY public.client_fund_receipts.id;


--
-- Name: client_fund_statement_counters; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statement_counters (
    firm_id bigint NOT NULL,
    year smallint NOT NULL,
    next_number bigint DEFAULT 1 NOT NULL,
    CONSTRAINT client_fund_statement_counters_next_number_check CHECK ((next_number > 0))
);


--
-- Name: client_fund_statement_expenses; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statement_expenses (
    firm_id bigint NOT NULL,
    statement_id bigint NOT NULL,
    expense_id bigint NOT NULL,
    entry_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    previous_status text DEFAULT 'registrada'::text NOT NULL,
    previous_funding_state text DEFAULT 'adiantada_escritorio_pendente'::text NOT NULL,
    CONSTRAINT client_fund_statement_expenses_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT client_fund_statement_expenses_previous_funding_state_check CHECK ((previous_funding_state = 'adiantada_escritorio_pendente'::text)),
    CONSTRAINT client_fund_statement_expenses_previous_status_check CHECK ((previous_status = ANY (ARRAY['registrada'::text, 'em_reembolso'::text])))
);


--
-- Name: client_fund_statement_fee_settlements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statement_fee_settlements (
    firm_id bigint NOT NULL,
    statement_id bigint NOT NULL,
    title_id bigint NOT NULL,
    settlement_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    CONSTRAINT client_fund_statement_fee_settlements_amount_cents_check CHECK ((amount_cents > 0))
);


--
-- Name: client_fund_statement_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statement_items (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    statement_id bigint NOT NULL,
    receipt_id bigint NOT NULL,
    legal_case_id bigint,
    origin text NOT NULL,
    cleared_on date NOT NULL,
    gross_cents bigint NOT NULL,
    fee_cents bigint NOT NULL,
    expense_cents bigint NOT NULL,
    tax_cents bigint NOT NULL,
    net_cents bigint NOT NULL,
    authorization_id bigint,
    fee_entry_id bigint,
    payout_entry_id bigint,
    fee_liability_entry_id bigint,
    expense_liability_entry_id bigint,
    tax_liability_entry_id bigint,
    case_fee_agreement_id bigint,
    CONSTRAINT client_fund_item_expense_liability_required CHECK (((expense_cents = 0) = (expense_liability_entry_id IS NULL))),
    CONSTRAINT client_fund_item_fee_liability_required CHECK (((fee_cents = 0) = (fee_liability_entry_id IS NULL))),
    CONSTRAINT client_fund_item_ledger_entry_required CHECK (((payout_entry_id IS NOT NULL) OR (fee_liability_entry_id IS NOT NULL) OR (expense_liability_entry_id IS NOT NULL) OR (tax_liability_entry_id IS NOT NULL))),
    CONSTRAINT client_fund_item_net_entry_required CHECK (((net_cents = 0) = (payout_entry_id IS NULL))),
    CONSTRAINT client_fund_item_tax_liability_required CHECK (((tax_cents = 0) = (tax_liability_entry_id IS NULL))),
    CONSTRAINT client_fund_statement_fee_basis_check CHECK (((fee_cents = 0) OR ((authorization_id IS NOT NULL) <> (case_fee_agreement_id IS NOT NULL)))),
    CONSTRAINT client_fund_statement_items_check CHECK ((gross_cents = (((fee_cents + expense_cents) + tax_cents) + net_cents))),
    CONSTRAINT client_fund_statement_items_expense_cents_check CHECK ((expense_cents >= 0)),
    CONSTRAINT client_fund_statement_items_fee_cents_check CHECK ((fee_cents >= 0)),
    CONSTRAINT client_fund_statement_items_gross_cents_check CHECK ((gross_cents > 0)),
    CONSTRAINT client_fund_statement_items_net_cents_check CHECK ((net_cents >= 0)),
    CONSTRAINT client_fund_statement_items_tax_cents_check CHECK ((tax_cents >= 0))
);


--
-- Name: client_fund_statement_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_fund_statement_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_fund_statement_items_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_fund_statement_items_id_seq OWNED BY public.client_fund_statement_items.id;


--
-- Name: client_fund_statement_reversals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statement_reversals (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    statement_id bigint NOT NULL,
    reversed_on date NOT NULL,
    reason_encrypted text NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: client_fund_statement_reversals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_fund_statement_reversals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_fund_statement_reversals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_fund_statement_reversals_id_seq OWNED BY public.client_fund_statement_reversals.id;


--
-- Name: client_fund_statements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_fund_statements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    year smallint NOT NULL,
    number bigint NOT NULL,
    gross_cents bigint NOT NULL,
    fees_cents bigint NOT NULL,
    expenses_cents bigint NOT NULL,
    tax_cents bigint NOT NULL,
    net_cents bigint NOT NULL,
    holding_account_id bigint NOT NULL,
    destination_account_id bigint NOT NULL,
    transferred_on date NOT NULL,
    tax_description_encrypted text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    proof_reference_encrypted text NOT NULL,
    CONSTRAINT client_fund_statements_expenses_cents_check CHECK ((expenses_cents >= 0)),
    CONSTRAINT client_fund_statements_fees_cents_check CHECK ((fees_cents >= 0)),
    CONSTRAINT client_fund_statements_gross_cents_check CHECK ((gross_cents > 0)),
    CONSTRAINT client_fund_statements_net_cents_check CHECK ((net_cents >= 0)),
    CONSTRAINT client_fund_statements_tax_cents_check CHECK ((tax_cents >= 0))
);


--
-- Name: client_fund_statements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_fund_statements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_fund_statements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_fund_statements_id_seq OWNED BY public.client_fund_statements.id;


--
-- Name: collection_outbox; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_outbox (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    reminder_id bigint NOT NULL,
    title_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    channel text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    status text DEFAULT 'pendente'::text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT collection_outbox_channel_check CHECK ((channel = ANY (ARRAY['email'::text, 'whatsapp'::text]))),
    CONSTRAINT collection_outbox_status_check CHECK ((status = ANY (ARRAY['pendente'::text, 'enviado'::text, 'cancelado'::text])))
);


--
-- Name: collection_outbox_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collection_outbox_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: collection_outbox_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collection_outbox_id_seq OWNED BY public.collection_outbox.id;


--
-- Name: collection_reminders; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_reminders (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    title_id bigint NOT NULL,
    offset_days smallint NOT NULL,
    channel text NOT NULL,
    timezone text DEFAULT 'America/Sao_Paulo'::text NOT NULL,
    scheduled_at timestamp with time zone NOT NULL,
    status text DEFAULT 'agendada'::text NOT NULL,
    active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT collection_reminders_channel_check CHECK ((channel = ANY (ARRAY['email'::text, 'whatsapp'::text]))),
    CONSTRAINT collection_reminders_offset_days_check CHECK (((offset_days >= '-30'::integer) AND (offset_days <= 30))),
    CONSTRAINT collection_reminders_status_check CHECK ((status = ANY (ARRAY['agendada'::text, 'sem_destinatario'::text, 'enfileirada'::text])))
);


--
-- Name: collection_reminders_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collection_reminders_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: collection_reminders_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collection_reminders_id_seq OWNED BY public.collection_reminders.id;


--
-- Name: confidential_access_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.confidential_access_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    resource_type character varying(20) NOT NULL,
    resource_id bigint NOT NULL,
    legal_case_id bigint,
    user_id bigint,
    user_pseudonym character varying(120),
    action character varying(20) NOT NULL,
    purpose character varying(120),
    accessed_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT confidential_access_logs_action_check CHECK (((action)::text = ANY ((ARRAY['open'::character varying, 'download'::character varying])::text[]))),
    CONSTRAINT confidential_access_logs_resource_type_check CHECK (((resource_type)::text = ANY ((ARRAY['legal_case'::character varying, 'vault_document'::character varying])::text[])))
);


--
-- Name: confidential_access_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.confidential_access_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: confidential_access_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.confidential_access_logs_id_seq OWNED BY public.confidential_access_logs.id;


--
-- Name: conflict_clearances; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.conflict_clearances (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    opportunity_id bigint NOT NULL,
    actor_user_id bigint NOT NULL,
    recorded_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    fingerprints jsonb NOT NULL,
    justification text NOT NULL,
    CONSTRAINT conflict_clearances_fingerprints_check CHECK (((jsonb_typeof(fingerprints) = 'array'::text) AND (jsonb_array_length(fingerprints) > 0)))
);


--
-- Name: conflict_clearances_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.conflict_clearances ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.conflict_clearances_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: connector_audit_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.connector_audit_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    provider text NOT NULL,
    event text NOT NULL,
    drive_id text,
    item_id text,
    etag text,
    vault_document_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT connector_audit_logs_event_check CHECK ((event = ANY (ARRAY['connect'::text, 'disconnect'::text, 'refresh_failed'::text, 'agent_search'::text, 'import'::text]))),
    CONSTRAINT connector_audit_logs_provider_check CHECK ((provider = 'microsoft_365'::text))
);


--
-- Name: connector_audit_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.connector_audit_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: connector_audit_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.connector_audit_logs_id_seq OWNED BY public.connector_audit_logs.id;


--
-- Name: connector_connections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.connector_connections (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    provider text NOT NULL,
    status text NOT NULL,
    account_label_encrypted text,
    access_token_encrypted text NOT NULL,
    refresh_token_encrypted text NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    scopes text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT connector_connections_provider_check CHECK ((provider = 'microsoft_365'::text)),
    CONSTRAINT connector_connections_status_check CHECK ((status = ANY (ARRAY['connected'::text, 'reconnect_required'::text])))
);


--
-- Name: connector_connections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.connector_connections_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: connector_connections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.connector_connections_id_seq OWNED BY public.connector_connections.id;


--
-- Name: connector_oauth_states; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.connector_oauth_states (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    provider text NOT NULL,
    session_id_hash character(64) NOT NULL,
    state_hash character(64) NOT NULL,
    code_verifier_encrypted text NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    used_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT connector_oauth_states_provider_check CHECK ((provider = 'microsoft_365'::text))
);


--
-- Name: connector_oauth_states_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.connector_oauth_states_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: connector_oauth_states_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.connector_oauth_states_id_seq OWNED BY public.connector_oauth_states.id;


--
-- Name: contact_consents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.contact_consents (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    purpose character varying(32) NOT NULL,
    status character varying(10) NOT NULL,
    text_version character varying(32) NOT NULL,
    text_hash character(64) NOT NULL,
    recorded_at timestamp with time zone NOT NULL,
    channel character varying(24) NOT NULL,
    ip_address text,
    user_agent text,
    recorded_by_id bigint,
    revoked_at timestamp with time zone,
    grant_id bigint,
    disposition character varying(24),
    authorized_address text,
    CONSTRAINT contact_consents_channel_check CHECK (((channel)::text = ANY ((ARRAY['website_form'::character varying, 'website_chatbot'::character varying, 'whatsapp'::character varying, 'client_portal'::character varying, 'manual'::character varying, 'telefone'::character varying, 'presencial'::character varying, 'staff'::character varying])::text[]))),
    CONSTRAINT contact_consents_check CHECK (((((status)::text = 'active'::text) AND (revoked_at IS NULL) AND (grant_id IS NULL)) OR (((status)::text = 'revoked'::text) AND (revoked_at IS NOT NULL) AND (revoked_at = recorded_at) AND (grant_id IS NOT NULL)))),
    CONSTRAINT contact_consents_check1 CHECK (((((status)::text = 'revoked'::text) AND ((purpose)::text = 'service_sensitive_data'::text) AND (disposition IS NOT NULL) AND ((disposition)::text = ANY ((ARRAY['cleared'::character varying, 'retained_art_11_ii_d'::character varying])::text[]))) OR ((((status)::text = 'active'::text) OR ((purpose)::text = ANY ((ARRAY['newsletter'::character varying, 'whatsapp_messaging'::character varying])::text[]))) AND (disposition IS NULL)))),
    CONSTRAINT contact_consents_purpose_check CHECK (((purpose)::text = ANY ((ARRAY['service_sensitive_data'::character varying, 'newsletter'::character varying, 'whatsapp_messaging'::character varying])::text[]))),
    CONSTRAINT contact_consents_status_check CHECK (((status)::text = ANY ((ARRAY['active'::character varying, 'revoked'::character varying])::text[])))
);


--
-- Name: contact_consents_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.contact_consents ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.contact_consents_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: contact_interactions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.contact_interactions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    author_user_id bigint,
    kind character varying(16) NOT NULL,
    direction character varying(8) NOT NULL,
    occurred_at timestamp with time zone NOT NULL,
    administrative boolean DEFAULT false NOT NULL,
    summary text,
    summary_cleared_by_id bigint,
    corrects_interaction_id bigint,
    opportunity_id bigint,
    channel text,
    entry_point character varying(128),
    CONSTRAINT contact_interactions_check CHECK ((corrects_interaction_id < id)),
    CONSTRAINT contact_interactions_check1 CHECK (((summary IS NULL) = (summary_cleared_by_id IS NOT NULL))),
    CONSTRAINT contact_interactions_check2 CHECK (((NOT administrative) OR ((kind)::text = ANY ((ARRAY['agendamento'::character varying, 'documentos'::character varying])::text[])) OR (((kind)::text = ANY ((ARRAY['ligacao'::character varying, 'email'::character varying])::text[])) AND ((direction)::text = 'saida'::text)))),
    CONSTRAINT contact_interactions_direction_check CHECK (((direction)::text = ANY ((ARRAY['entrada'::character varying, 'saida'::character varying, 'interna'::character varying])::text[]))),
    CONSTRAINT contact_interactions_kind_check CHECK (((kind)::text = ANY ((ARRAY['ligacao'::character varying, 'email'::character varying, 'reuniao'::character varying, 'whatsapp'::character varying, 'nota'::character varying, 'agendamento'::character varying, 'documentos'::character varying])::text[])))
);


--
-- Name: contact_interactions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.contact_interactions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.contact_interactions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: contacts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.contacts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_type character varying(255) NOT NULL,
    status character varying(255) NOT NULL,
    source character varying(255) NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255),
    phone character varying(255),
    subject text,
    description text,
    privacy_acknowledged_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    legal_basis character varying(32),
    anonymized_at timestamp without time zone,
    is_company boolean DEFAULT false NOT NULL,
    timezone text DEFAULT 'America/Sao_Paulo'::text NOT NULL,
    contract_mandate_ended_on date,
    tax_document_encrypted text,
    CONSTRAINT contacts_legal_basis_check CHECK (((legal_basis)::text = 'lgpd_7_v'::text))
);


--
-- Name: contacts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.contacts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: contacts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.contacts_id_seq OWNED BY public.contacts.id;


--
-- Name: court_calendar_years; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.court_calendar_years (
    id bigint NOT NULL,
    court_id bigint NOT NULL,
    year integer NOT NULL,
    legal_basis character varying(500) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: court_calendar_years_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.court_calendar_years_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: court_calendar_years_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.court_calendar_years_id_seq OWNED BY public.court_calendar_years.id;


--
-- Name: court_credentials; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.court_credentials (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint,
    court_ref character varying(40),
    portal_name character varying(255) NOT NULL,
    login text NOT NULL,
    password text NOT NULL,
    notes text,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    holder_user_id bigint
);


--
-- Name: court_credentials_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.court_credentials_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: court_credentials_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.court_credentials_id_seq OWNED BY public.court_credentials.id;


--
-- Name: court_units; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.court_units (
    id bigint NOT NULL,
    court_id bigint NOT NULL,
    parent_id bigint,
    kind character varying(30) NOT NULL,
    name character varying(255) NOT NULL,
    external_code character varying(40),
    active boolean DEFAULT true NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    time_zone character varying(64)
);


--
-- Name: court_units_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.court_units_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: court_units_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.court_units_id_seq OWNED BY public.court_units.id;


--
-- Name: courts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.courts (
    id bigint NOT NULL,
    segment integer NOT NULL,
    tribunal_code integer NOT NULL,
    acronym character varying(20) NOT NULL,
    name character varying(255) NOT NULL,
    state character varying(2),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    time_zone character varying(64)
);


--
-- Name: courts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.courts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: courts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.courts_id_seq OWNED BY public.courts.id;


--
-- Name: crm_conflict_records; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.crm_conflict_records (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    subject_name text NOT NULL,
    subject_document_index text,
    opposing_parties jsonb NOT NULL,
    opposing_party_names text NOT NULL,
    triage_date date NOT NULL,
    erased_on date NOT NULL,
    purge_on date,
    subject_document text,
    kind text DEFAULT 'ex_lead'::text NOT NULL,
    engagement_start_year integer,
    engagement_end_year integer,
    CONSTRAINT crm_conflict_records_engagement_years CHECK ((((engagement_start_year IS NULL) = (engagement_end_year IS NULL)) AND ((engagement_start_year IS NULL) OR (engagement_end_year >= engagement_start_year)))),
    CONSTRAINT crm_conflict_records_kind_check CHECK ((kind = ANY (ARRAY['ex_lead'::text, 'ex_cliente'::text]))),
    CONSTRAINT crm_conflict_records_purge_by_kind CHECK ((((kind = 'ex_lead'::text) AND (purge_on IS NOT NULL)) OR ((kind = 'ex_cliente'::text) AND (purge_on IS NULL))))
);


--
-- Name: crm_conflict_records_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.crm_conflict_records ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.crm_conflict_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: crm_funnel_aggregates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.crm_funnel_aggregates (
    firm_id bigint NOT NULL,
    period_month date NOT NULL,
    practice_area text NOT NULL,
    source_channel text,
    outcome text NOT NULL,
    loss_reason text,
    assignee_membership_id bigint,
    count bigint NOT NULL,
    CONSTRAINT crm_funnel_aggregates_count_check CHECK ((count > 0)),
    CONSTRAINT crm_funnel_aggregates_outcome_check CHECK ((outcome = ANY (ARRAY['won'::text, 'lost'::text])))
);


--
-- Name: data_subject_request_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.data_subject_request_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    request_id bigint NOT NULL,
    actor_user_id bigint,
    actor_kind character varying(32) NOT NULL,
    event_type character varying(64) NOT NULL,
    from_status character varying(32),
    to_status character varying(32),
    summary_encrypted text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT data_subject_request_events_actor_kind_check CHECK (((actor_kind)::text = ANY ((ARRAY['staff'::character varying, 'portal_client'::character varying, 'system'::character varying])::text[])))
);


--
-- Name: data_subject_request_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.data_subject_request_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: data_subject_request_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.data_subject_request_events_id_seq OWNED BY public.data_subject_request_events.id;


--
-- Name: data_subject_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.data_subject_requests (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint,
    request_type character varying(64) NOT NULL,
    channel character varying(32) NOT NULL,
    received_on date NOT NULL,
    due_on date NOT NULL,
    simplified_replied_at timestamp with time zone,
    status character varying(32) NOT NULL,
    identity_verified_at timestamp with time zone,
    identity_verified_by_user_id bigint,
    identity_verification_method_encrypted text,
    created_by_user_id bigint,
    decided_by_user_id bigint,
    decided_at timestamp with time zone,
    decision_reason_encrypted text,
    response_text_encrypted text,
    response_sent_at timestamp with time zone,
    response_channel character varying(32),
    export_vault_document_id bigint,
    export_status character varying(32),
    export_expires_at timestamp with time zone,
    export_error_code character varying(64),
    export_claimed_at timestamp with time zone,
    correction_task_id bigint,
    pseudonymized_at timestamp with time zone,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT data_subject_requests_channel_check CHECK (((channel)::text = ANY ((ARRAY['manual'::character varying, 'website_form'::character varying, 'website_chatbot'::character varying, 'whatsapp'::character varying, 'client_portal'::character varying])::text[]))),
    CONSTRAINT data_subject_requests_export_status_check CHECK (((export_status IS NULL) OR ((export_status)::text = ANY ((ARRAY['pending'::character varying, 'processing'::character varying, 'ready'::character varying, 'failed'::character varying, 'expired'::character varying])::text[])))),
    CONSTRAINT data_subject_requests_response_channel_check CHECK (((response_channel IS NULL) OR ((response_channel)::text = ANY ((ARRAY['portal'::character varying, 'manual'::character varying])::text[])))),
    CONSTRAINT data_subject_requests_status_check CHECK (((status)::text = ANY ((ARRAY['recebida'::character varying, 'identidade_pendente'::character varying, 'em_analise'::character varying, 'atendida'::character varying, 'negada_parcial'::character varying, 'negada'::character varying, 'cancelada'::character varying])::text[]))),
    CONSTRAINT data_subject_requests_type_check CHECK (((request_type)::text = ANY ((ARRAY['confirmacao'::character varying, 'acesso'::character varying, 'correcao'::character varying, 'anonimizacao_bloqueio_eliminacao'::character varying, 'portabilidade'::character varying, 'eliminacao'::character varying, 'informacao_compartilhamento'::character varying, 'revogacao_consentimento'::character varying])::text[])))
);


--
-- Name: data_subject_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.data_subject_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: data_subject_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.data_subject_requests_id_seq OWNED BY public.data_subject_requests.id;


--
-- Name: deadline_reviews; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.deadline_reviews (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    deadline_id bigint NOT NULL,
    calendar_entry_id bigint,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    previous_fatal_deadline date NOT NULL,
    proposed_fatal_deadline date NOT NULL,
    previous_soft_deadline date NOT NULL,
    proposed_soft_deadline date NOT NULL,
    proposed_publication_date date,
    reason character varying(1000) NOT NULL,
    proposed_calculation jsonb NOT NULL,
    resolved_by_id bigint,
    resolved_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: deadline_reviews_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.deadline_reviews_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: deadline_reviews_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.deadline_reviews_id_seq OWNED BY public.deadline_reviews.id;


--
-- Name: deadlines; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.deadlines (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    assignee_id bigint,
    kind character varying(255) NOT NULL,
    title character varying(255) NOT NULL,
    availability_date date,
    publication_date date,
    soft_deadline date NOT NULL,
    fatal_deadline date NOT NULL,
    completed_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    trigger_kind character varying(255),
    trigger_date date,
    length integer,
    unit character varying(255),
    doubled_reason character varying(255),
    court_ref character varying(255),
    calculation jsonb,
    soft_offset_days integer DEFAULT 2 NOT NULL,
    workflow_status character varying(255),
    cancelled_at timestamp(6) without time zone,
    cancelled_by_id bigint,
    cancellation_reason text,
    substantive_nature character varying(20),
    alternate_trigger_kind character varying(40),
    alternate_trigger_date date,
    portal_visible boolean DEFAULT false NOT NULL
);


--
-- Name: deadlines_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.deadlines_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: deadlines_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.deadlines_id_seq OWNED BY public.deadlines.id;


--
-- Name: djen_tribunals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.djen_tribunals (
    id bigint NOT NULL,
    acronym character varying(20) NOT NULL,
    name character varying(255) NOT NULL,
    state character varying(2),
    last_sent_on date,
    checked_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: djen_tribunals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.djen_tribunals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: djen_tribunals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.djen_tribunals_id_seq OWNED BY public.djen_tribunals.id;


--
-- Name: document_clause_versions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_clause_versions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    clause_id bigint NOT NULL,
    version_number integer NOT NULL,
    category character varying(40) NOT NULL,
    title character varying(200) NOT NULL,
    tags character varying(300) DEFAULT ''::character varying NOT NULL,
    applies_to character varying(120),
    body text NOT NULL,
    change_note character varying(500),
    created_by_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_clause_versions_body_size CHECK ((char_length(body) <= 20000))
);


--
-- Name: document_clause_versions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_clause_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_clause_versions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_clause_versions_id_seq OWNED BY public.document_clause_versions.id;


--
-- Name: document_clauses; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_clauses (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    category character varying(40) NOT NULL,
    title character varying(200) NOT NULL,
    tags character varying(300) DEFAULT ''::character varying NOT NULL,
    applies_to character varying(120),
    active boolean DEFAULT true NOT NULL,
    current_version_id bigint,
    revision bigint DEFAULT 1 NOT NULL,
    created_by_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_clauses_category_check CHECK (((category)::text = ANY ((ARRAY['honorarios'::character varying, 'confidencialidade'::character varying, 'foro'::character varying, 'rescisao'::character varying, 'lgpd'::character varying, 'procuracao'::character varying, 'outros'::character varying])::text[])))
);


--
-- Name: document_clauses_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_clauses_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_clauses_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_clauses_id_seq OWNED BY public.document_clauses.id;


--
-- Name: document_generations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_generations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    request_id character varying(64) NOT NULL,
    template_id bigint NOT NULL,
    template_version_id bigint NOT NULL,
    clause_version_ids text DEFAULT '[]'::text NOT NULL,
    legal_case_id bigint,
    contact_id bigint,
    vault_document_id bigint,
    values_encrypted text,
    created_by_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    scrubbed_at timestamp with time zone,
    CONSTRAINT document_generations_request_size CHECK (((char_length((request_id)::text) >= 8) AND (char_length((request_id)::text) <= 64)))
);


--
-- Name: document_generations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_generations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_generations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_generations_id_seq OWNED BY public.document_generations.id;


--
-- Name: document_obligation_alerts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_obligation_alerts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    obligation_id bigint NOT NULL,
    due_on date NOT NULL,
    slot integer NOT NULL,
    recipient_count integer DEFAULT 0 NOT NULL,
    claimed_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: document_obligation_alerts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_obligation_alerts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_obligation_alerts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_obligation_alerts_id_seq OWNED BY public.document_obligation_alerts.id;


--
-- Name: document_obligation_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_obligation_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    obligation_id bigint NOT NULL,
    action character varying(40) NOT NULL,
    from_status character varying(16),
    to_status character varying(16),
    actor_user_id bigint,
    actor_pseudonym character varying(64),
    reason_encrypted text,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: document_obligation_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_obligation_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_obligation_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_obligation_events_id_seq OWNED BY public.document_obligation_events.id;


--
-- Name: document_obligations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_obligations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    kind character varying(40) NOT NULL,
    title_encrypted text NOT NULL,
    notes_encrypted text,
    legal_case_id bigint,
    contact_id bigint,
    vault_document_id bigint,
    due_on date NOT NULL,
    series_start_on date NOT NULL,
    occurrence_index integer DEFAULT 0 NOT NULL,
    recurrence_kind character varying(16) DEFAULT 'none'::character varying NOT NULL,
    recurrence_interval_days integer,
    recurrence_ends_on date,
    lead_days character varying(64) DEFAULT '30,15,7,1'::character varying NOT NULL,
    responsible_user_id bigint,
    status character varying(16) DEFAULT 'aberta'::character varying NOT NULL,
    snoozed_until date,
    snooze_count integer DEFAULT 0 NOT NULL,
    renewed_from_id bigint,
    closed_at timestamp with time zone,
    closed_by_user_id bigint,
    created_by_user_id bigint,
    updated_by_user_id bigint,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_obligations_custom_interval_check CHECK (((((recurrence_kind)::text = 'custom_days'::text) AND ((recurrence_interval_days >= 1) AND (recurrence_interval_days <= 3660))) OR (((recurrence_kind)::text <> 'custom_days'::text) AND (recurrence_interval_days IS NULL)))),
    CONSTRAINT document_obligations_kind_check CHECK (((kind)::text = ANY ((ARRAY['vencimento_documento'::character varying, 'renovacao_contrato'::character varying, 'validade_procuracao'::character varying, 'validade_certidao'::character varying, 'obrigacao_pagamento'::character varying, 'obrigacao_entrega'::character varying, 'outro'::character varying])::text[]))),
    CONSTRAINT document_obligations_occurrence_check CHECK (((occurrence_index >= 0) AND (snooze_count >= 0))),
    CONSTRAINT document_obligations_recurrence_check CHECK (((recurrence_kind)::text = ANY ((ARRAY['none'::character varying, 'monthly'::character varying, 'yearly'::character varying, 'custom_days'::character varying])::text[]))),
    CONSTRAINT document_obligations_status_check CHECK (((status)::text = ANY ((ARRAY['aberta'::character varying, 'cumprida'::character varying, 'renovada'::character varying, 'cancelada'::character varying])::text[])))
);


--
-- Name: document_obligations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_obligations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_obligations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_obligations_id_seq OWNED BY public.document_obligations.id;


--
-- Name: document_requirements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_requirements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    vault_document_id bigint,
    label_encrypted text NOT NULL,
    expected_kind text NOT NULL,
    max_age_days integer,
    status text NOT NULL,
    manual_validation boolean DEFAULT false NOT NULL,
    reviewed_by_id bigint,
    reviewed_at timestamp with time zone,
    review_notes_encrypted text,
    created_by_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    portal_requested boolean DEFAULT false NOT NULL,
    portal_instruction_encrypted text,
    portal_due_on date,
    portal_client_message_encrypted text,
    portal_notified_at timestamp with time zone,
    CONSTRAINT document_requirements_expected_kind_check CHECK ((expected_kind = ANY (ARRAY['rg_cnh'::text, 'cpf'::text, 'comprovante_residencia'::text, 'procuracao'::text, 'contrato_social'::text, 'certidao'::text, 'comprovante_renda'::text, 'outro'::text]))),
    CONSTRAINT document_requirements_max_age_days_check CHECK (((max_age_days IS NULL) OR (max_age_days > 0))),
    CONSTRAINT document_requirements_status_check CHECK ((status = ANY (ARRAY['pendente'::text, 'recebido'::text, 'em_validacao'::text, 'validado'::text, 'requer_atencao'::text, 'recusado'::text])))
);


--
-- Name: document_requirements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_requirements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_requirements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_requirements_id_seq OWNED BY public.document_requirements.id;


--
-- Name: document_template_publications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_template_publications (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    template_id bigint NOT NULL,
    version_id bigint,
    action character varying(20) NOT NULL,
    actor_user_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_template_publications_action_check CHECK (((action)::text = ANY ((ARRAY['publicado'::character varying, 'despublicado'::character varying])::text[])))
);


--
-- Name: document_template_publications_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_template_publications_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_template_publications_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_template_publications_id_seq OWNED BY public.document_template_publications.id;


--
-- Name: document_template_versions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_template_versions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    template_id bigint NOT NULL,
    version_number integer NOT NULL,
    source text NOT NULL,
    required_fields text DEFAULT '[]'::text NOT NULL,
    clause_refs text DEFAULT '[]'::text NOT NULL,
    change_note character varying(500),
    created_by_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_template_versions_source_size CHECK ((char_length(source) <= 65536))
);


--
-- Name: document_template_versions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_template_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_template_versions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_template_versions_id_seq OWNED BY public.document_template_versions.id;


--
-- Name: document_templates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_templates (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    name character varying(200) NOT NULL,
    document_type character varying(40) NOT NULL,
    restricted boolean DEFAULT false NOT NULL,
    published_version_id bigint,
    revision bigint DEFAULT 1 NOT NULL,
    created_by_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_templates_document_type_check CHECK (((document_type)::text = ANY ((ARRAY['contract'::character varying, 'petition'::character varying, 'power_of_attorney'::character varying, 'evidence'::character varying, 'receipt'::character varying, 'other'::character varying])::text[])))
);


--
-- Name: document_templates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_templates_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_templates_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_templates_id_seq OWNED BY public.document_templates.id;


--
-- Name: document_validation_results; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.document_validation_results (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    requirement_id bigint NOT NULL,
    vault_document_id bigint NOT NULL,
    requested_by_id bigint,
    outcome text NOT NULL,
    detected_kind text NOT NULL,
    kind_matches boolean,
    legibility text NOT NULL,
    detected_issue_date date,
    detected_expiry_date date,
    age_days integer,
    within_max_age boolean,
    holder_name_matches text NOT NULL,
    completeness text NOT NULL,
    confidence text NOT NULL,
    issues_json_encrypted text NOT NULL,
    summary_encrypted text,
    provider text,
    model text,
    finish_reason text,
    input_tokens bigint,
    output_tokens bigint,
    thought_tokens bigint,
    total_tokens bigint,
    request_id text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT document_validation_results_completeness_check CHECK ((completeness = ANY (ARRAY['complete'::text, 'incomplete'::text, 'indeterminado'::text]))),
    CONSTRAINT document_validation_results_confidence_check CHECK ((confidence = ANY (ARRAY['high'::text, 'medium'::text, 'low'::text, 'indeterminado'::text]))),
    CONSTRAINT document_validation_results_detected_kind_check CHECK ((detected_kind = ANY (ARRAY['rg_cnh'::text, 'cpf'::text, 'comprovante_residencia'::text, 'procuracao'::text, 'contrato_social'::text, 'certidao'::text, 'comprovante_renda'::text, 'outro'::text, 'indeterminado'::text]))),
    CONSTRAINT document_validation_results_holder_name_matches_check CHECK ((holder_name_matches = ANY (ARRAY['match'::text, 'mismatch'::text, 'indeterminado'::text]))),
    CONSTRAINT document_validation_results_legibility_check CHECK ((legibility = ANY (ARRAY['ok'::text, 'poor'::text, 'unreadable'::text, 'indeterminado'::text]))),
    CONSTRAINT document_validation_results_outcome_check CHECK ((outcome = ANY (ARRAY['ok'::text, 'requer_atencao'::text, 'manual'::text, 'sealed'::text, 'error'::text])))
);


--
-- Name: document_validation_results_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.document_validation_results_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: document_validation_results_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.document_validation_results_id_seq OWNED BY public.document_validation_results.id;


--
-- Name: domicilio_clients; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.domicilio_clients (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    cnpj character varying(14) NOT NULL,
    legal_name character varying(255) NOT NULL,
    legal_nature character varying(20) DEFAULT 'private'::character varying NOT NULL,
    representation_confirmed_on date,
    representation_reference text,
    representation_recorded_by_id bigint,
    authorization_signed_on date,
    authorization_signed_by character varying(255),
    authorization_reference text,
    authorization_recorded_by_id bigint,
    dpa_signed_on date,
    dpa_reference text,
    dpa_recorded_by_id bigint,
    monitoring_enabled boolean DEFAULT false NOT NULL,
    monitoring_changed_at timestamp(6) without time zone,
    listed_through date,
    last_listed_at timestamp(6) without time zone,
    last_list_error character varying(120),
    contract_ended_on date,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT domicilio_clients_legal_nature_check CHECK (((legal_nature)::text = ANY ((ARRAY['private'::character varying, 'public'::character varying])::text[])))
);


--
-- Name: domicilio_clients_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.domicilio_clients_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: domicilio_clients_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.domicilio_clients_id_seq OWNED BY public.domicilio_clients.id;


--
-- Name: domicilio_communications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.domicilio_communications (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    domicilio_client_id bigint NOT NULL,
    legal_case_id bigint,
    source_id character varying(64) NOT NULL,
    source_process text NOT NULL,
    case_number_index character varying(64),
    court_ref character varying(10),
    court_name character varying(255),
    court_unit character varying(255),
    communication_type character varying(20) NOT NULL,
    intimation_kind character varying(40),
    personal boolean,
    sealed_at_source boolean DEFAULT false NOT NULL,
    term_length integer,
    term_unit character varying(20),
    sent_on date NOT NULL,
    ciencia_due_on date,
    portal_status character varying(30) NOT NULL,
    portal_ciencia_on date,
    portal_tacit boolean DEFAULT false NOT NULL,
    opening_claimed_at timestamp(6) without time zone,
    opened_at timestamp(6) without time zone,
    opened_by_id bigint,
    content text,
    djen_publication_id bigint,
    outcome character varying(40) DEFAULT 'pending'::character varying NOT NULL,
    deadline_id bigint,
    alert_kind character varying(40),
    alert_raised_at timestamp(6) without time zone,
    suggested_task_due_on date,
    task_id bigint,
    last_seen_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: domicilio_communications_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.domicilio_communications_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: domicilio_communications_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.domicilio_communications_id_seq OWNED BY public.domicilio_communications.id;


--
-- Name: domicilio_credentials; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.domicilio_credentials (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    domicilio_client_id bigint NOT NULL,
    secret text NOT NULL,
    tenant_id character varying(64),
    tested_at timestamp(6) without time zone,
    test_ok boolean,
    set_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: domicilio_credentials_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.domicilio_credentials_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: domicilio_credentials_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.domicilio_credentials_id_seq OWNED BY public.domicilio_credentials.id;


--
-- Name: domicilio_openings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.domicilio_openings (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    domicilio_client_id bigint NOT NULL,
    domicilio_communication_id bigint NOT NULL,
    user_id bigint,
    cpf text,
    user_pseudonym character varying(64),
    client_cnpj character varying(14) NOT NULL,
    source_id character varying(64) NOT NULL,
    communication_type character varying(20) NOT NULL,
    opened_at_utc timestamp(6) without time zone NOT NULL,
    court_local_at character varying(80) NOT NULL,
    court_time_zone character varying(64) NOT NULL,
    court_local_date date NOT NULL,
    http_status integer,
    result character varying(30) NOT NULL,
    confirmation_text text NOT NULL
);


--
-- Name: domicilio_openings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.domicilio_openings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: domicilio_openings_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.domicilio_openings_id_seq OWNED BY public.domicilio_openings.id;


--
-- Name: domicilio_representatives; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.domicilio_representatives (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    domicilio_client_id bigint NOT NULL,
    user_id bigint NOT NULL,
    cpf text NOT NULL,
    cpf_hint character varying(2) NOT NULL,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: domicilio_representatives_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.domicilio_representatives_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: domicilio_representatives_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.domicilio_representatives_id_seq OWNED BY public.domicilio_representatives.id;


--
-- Name: economic_indices; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.economic_indices (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    series text NOT NULL,
    month date NOT NULL,
    rate_ppm bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT economic_indices_month_check CHECK ((EXTRACT(day FROM month) = (1)::numeric)),
    CONSTRAINT economic_indices_series_check CHECK ((series = ANY (ARRAY['ipca'::text, 'taxa_legal'::text])))
);


--
-- Name: economic_indices_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.economic_indices_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: economic_indices_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.economic_indices_id_seq OWNED BY public.economic_indices.id;


--
-- Name: expert_examinations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.expert_examinations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    responsible_user_id bigint,
    created_by_id bigint,
    expert_name character varying(255) NOT NULL,
    specialty character varying(255),
    appointment_order_date date,
    examination_at timestamp(6) without time zone,
    examination_place character varying(500),
    report_due_on date,
    assistant_expert_name character varying(255),
    fee_cents bigint,
    currency character varying(255) DEFAULT 'BRL'::character varying NOT NULL,
    status character varying(255) DEFAULT 'appointed'::character varying NOT NULL,
    notes text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: expert_examinations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.expert_examinations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: expert_examinations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.expert_examinations_id_seq OWNED BY public.expert_examinations.id;


--
-- Name: export_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.export_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint,
    export_kind character varying(64) NOT NULL,
    row_count bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: export_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.export_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: export_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.export_logs_id_seq OWNED BY public.export_logs.id;


--
-- Name: failed_jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.failed_jobs (
    id bigint NOT NULL,
    job_id character varying(36) NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    error text NOT NULL,
    failed_at timestamp(6) without time zone NOT NULL
);


--
-- Name: failed_jobs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.failed_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: failed_jobs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.failed_jobs_id_seq OWNED BY public.failed_jobs.id;


--
-- Name: fee_retention_authorizations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.fee_retention_authorizations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    legal_case_id bigint,
    kind text NOT NULL,
    clause_encrypted text,
    signed_on date,
    revoked_at timestamp with time zone,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    document_reference_encrypted text NOT NULL,
    CONSTRAINT fee_retention_authorizations_check CHECK ((((kind = 'clausula_contratual'::text) AND (clause_encrypted IS NOT NULL) AND (signed_on IS NULL)) OR ((kind = 'autorizacao_especial'::text) AND (clause_encrypted IS NULL) AND (signed_on IS NOT NULL)))),
    CONSTRAINT fee_retention_authorizations_kind_check CHECK ((kind = ANY (ARRAY['clausula_contratual'::text, 'autorizacao_especial'::text])))
);


--
-- Name: fee_retention_authorizations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.fee_retention_authorizations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: fee_retention_authorizations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.fee_retention_authorizations_id_seq OWNED BY public.fee_retention_authorizations.id;


--
-- Name: filing_proofs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.filing_proofs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    deadline_id bigint NOT NULL,
    uploaded_by_id bigint,
    protocol_number text NOT NULL,
    filed_at timestamp(6) without time zone NOT NULL,
    disk character varying(255) NOT NULL,
    storage_path character varying(500) NOT NULL,
    size bigint NOT NULL,
    mime character varying(255) NOT NULL,
    sha256 character varying(64) NOT NULL,
    is_encrypted boolean DEFAULT false NOT NULL,
    review_status character varying(255),
    reviewed_by_id bigint,
    reviewed_at timestamp(6) without time zone,
    return_reason text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    source_cleanup_pending boolean DEFAULT false NOT NULL,
    source_cleanup_disk text,
    source_cleanup_path text,
    erased_at timestamp with time zone
);


--
-- Name: filing_proofs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.filing_proofs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: filing_proofs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.filing_proofs_id_seq OWNED BY public.filing_proofs.id;


--
-- Name: finance_accounts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_accounts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    kind text NOT NULL,
    name character varying(100) NOT NULL,
    bank_code character varying(12),
    branch character varying(30),
    account_number_encrypted text,
    account_number_last4 character varying(4),
    active boolean DEFAULT true NOT NULL,
    opening_balance_cents bigint DEFAULT 0 NOT NULL,
    opened_on date NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_accounts_account_number_last4_check CHECK (((account_number_last4 IS NULL) OR ((account_number_last4)::text ~ '^[0-9]{4}$'::text))),
    CONSTRAINT finance_accounts_kind_check CHECK ((kind = ANY (ARRAY['banco'::text, 'caixa'::text, 'transitoria_terceiros'::text]))),
    CONSTRAINT finance_accounts_name_check CHECK ((length(btrim((name)::text)) > 0))
);


--
-- Name: finance_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_entries (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    account_id bigint NOT NULL,
    category_id bigint NOT NULL,
    amount_cents bigint NOT NULL,
    direction text NOT NULL,
    occurred_on date NOT NULL,
    competence_month date NOT NULL,
    description text NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    reverses_entry_id bigint,
    transfer_group_id uuid,
    reversal_reason_encrypted text,
    CONSTRAINT finance_entries_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT finance_entries_competence_month_check CHECK ((EXTRACT(day FROM competence_month) = (1)::numeric)),
    CONSTRAINT finance_entries_direction_check CHECK ((direction = ANY (ARRAY['entrada'::text, 'saida'::text]))),
    CONSTRAINT finance_entries_reversal_reason_encrypted_check CHECK (((reverses_entry_id IS NULL) = (reversal_reason_encrypted IS NULL)))
);


--
-- Name: finance_account_balances; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.finance_account_balances AS
 SELECT a.firm_id,
    a.id AS account_id,
    ((a.opening_balance_cents)::numeric + COALESCE(sum(
        CASE e.direction
            WHEN 'entrada'::text THEN e.amount_cents
            ELSE (- e.amount_cents)
        END), (0)::numeric)) AS balance_cents
   FROM (public.finance_accounts a
     LEFT JOIN public.finance_entries e ON (((e.firm_id = a.firm_id) AND (e.account_id = a.id))))
  GROUP BY a.firm_id, a.id, a.opening_balance_cents;


--
-- Name: finance_accounts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_accounts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_accounts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_accounts_id_seq OWNED BY public.finance_accounts.id;


--
-- Name: finance_budget_lines; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_budget_lines (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    budget_id bigint NOT NULL,
    category_id bigint NOT NULL,
    month smallint NOT NULL,
    planned_cents bigint NOT NULL,
    CONSTRAINT finance_budget_lines_month_check CHECK (((month >= 1) AND (month <= 12))),
    CONSTRAINT finance_budget_lines_planned_cents_check CHECK ((planned_cents >= 0))
);


--
-- Name: finance_budget_lines_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_budget_lines_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_budget_lines_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_budget_lines_id_seq OWNED BY public.finance_budget_lines.id;


--
-- Name: finance_budgets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_budgets (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    year smallint NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_budgets_year_check CHECK (((year >= 1900) AND (year <= 2200)))
);


--
-- Name: finance_budgets_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_budgets_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_budgets_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_budgets_id_seq OWNED BY public.finance_budgets.id;


--
-- Name: finance_categories; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_categories (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    code text NOT NULL,
    name character varying(100) NOT NULL,
    nature text NOT NULL,
    active boolean DEFAULT true NOT NULL,
    CONSTRAINT finance_categories_case_fee_code_check CHECK (((code <> ALL (ARRAY['sucumbencia_pendente_rateio'::text, 'sucumbencia_devida_advogado'::text])) OR (nature = 'passivo_terceiros'::text))),
    CONSTRAINT finance_categories_name_check CHECK ((length(btrim((name)::text)) > 0)),
    CONSTRAINT finance_categories_nature_check CHECK ((nature = ANY (ARRAY['receita'::text, 'despesa'::text, 'passivo_terceiros'::text, 'retirada_socio'::text, 'transferencia'::text, 'despesa_pessoal'::text])))
);


--
-- Name: finance_categories_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_categories_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_categories_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_categories_id_seq OWNED BY public.finance_categories.id;


--
-- Name: finance_charge_settlements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_charge_settlements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    charge_id bigint NOT NULL,
    provider text NOT NULL,
    provider_payment_id text NOT NULL,
    kind text NOT NULL,
    entry_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_charge_settlements_kind_check CHECK ((kind = ANY (ARRAY['receipt'::text, 'fee'::text])))
);


--
-- Name: finance_charge_settlements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_charge_settlements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_charge_settlements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_charge_settlements_id_seq OWNED BY public.finance_charge_settlements.id;


--
-- Name: finance_charges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_charges (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    connection_id bigint NOT NULL,
    title_id bigint NOT NULL,
    provider text NOT NULL,
    provider_charge_id text,
    kind text NOT NULL,
    amount_cents bigint NOT NULL,
    due_on date NOT NULL,
    status text NOT NULL,
    payment_payload_encrypted text,
    generic_description text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    external_reference text,
    contact_id bigint,
    payer_name_encrypted text,
    payer_document_encrypted text,
    payment_line_encrypted text,
    multa_bps_snapshot integer DEFAULT 0 NOT NULL,
    encargos_mode_snapshot text DEFAULT 'legal'::text NOT NULL,
    interest_monthly_bps_snapshot integer DEFAULT 0 NOT NULL,
    cancellation_attempts smallint DEFAULT 0 NOT NULL,
    cancellation_next_attempt_at timestamp with time zone,
    cancellation_error_code text,
    cancellation_lease_until timestamp with time zone,
    provider_creation_lease_until timestamp with time zone,
    last_error_code text,
    credential_version_snapshot bigint DEFAULT 1 NOT NULL,
    cancellation_claim_token uuid,
    CONSTRAINT finance_charges_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT finance_charges_credential_version_snapshot_check CHECK ((credential_version_snapshot > 0)),
    CONSTRAINT finance_charges_encargos_mode_snapshot_check CHECK ((encargos_mode_snapshot = ANY (ARRAY['legal'::text, 'contratual'::text, 'nenhum'::text]))),
    CONSTRAINT finance_charges_interest_monthly_bps_snapshot_check CHECK (((interest_monthly_bps_snapshot >= 0) AND (interest_monthly_bps_snapshot <= 10000))),
    CONSTRAINT finance_charges_kind_check CHECK ((kind = ANY (ARRAY['boleto'::text, 'pix'::text]))),
    CONSTRAINT finance_charges_multa_bps_snapshot_check CHECK (((multa_bps_snapshot >= 0) AND (multa_bps_snapshot <= 10000))),
    CONSTRAINT finance_charges_provider_check CHECK ((provider = ANY (ARRAY['asaas'::text, 'efi'::text]))),
    CONSTRAINT finance_charges_status_check CHECK ((status = ANY (ARRAY['criando'::text, 'aguardando_dados'::text, 'pendente'::text, 'confirmado'::text, 'recebido'::text, 'pago_simulado'::text, 'cancelamento_pendente'::text, 'cancelado'::text, 'pago_apos_cancelamento'::text, 'refundado'::text, 'requer_conciliacao'::text, 'erro'::text])))
);


--
-- Name: finance_charges_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_charges_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_charges_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_charges_id_seq OWNED BY public.finance_charges.id;


--
-- Name: finance_contact_documents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_contact_documents (
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    document_kind text NOT NULL,
    document_encrypted text NOT NULL,
    updated_by bigint NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_contact_documents_document_kind_check CHECK ((document_kind = ANY (ARRAY['cpf'::text, 'cnpj'::text])))
);


--
-- Name: finance_entries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_entries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_entries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_entries_id_seq OWNED BY public.finance_entries.id;


--
-- Name: finance_entry_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_entry_links (
    entry_id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint,
    legal_case_id bigint,
    CONSTRAINT finance_entry_links_check CHECK (((contact_id IS NOT NULL) OR (legal_case_id IS NOT NULL)))
);


--
-- Name: finance_title_charges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_title_charges (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    title_id bigint NOT NULL,
    multa_bps integer DEFAULT 0 NOT NULL,
    encargos_mode text DEFAULT 'legal'::text NOT NULL,
    contratual_monthly_bps integer,
    collection_task_created_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_title_charges_check CHECK (((encargos_mode = 'contratual'::text) = (contratual_monthly_bps IS NOT NULL))),
    CONSTRAINT finance_title_charges_contratual_monthly_bps_check CHECK (((contratual_monthly_bps >= 0) AND (contratual_monthly_bps <= 10000))),
    CONSTRAINT finance_title_charges_encargos_mode_check CHECK ((encargos_mode = ANY (ARRAY['legal'::text, 'contratual'::text, 'nenhum'::text]))),
    CONSTRAINT finance_title_charges_multa_bps_check CHECK (((multa_bps >= 0) AND (multa_bps <= 10000)))
);


--
-- Name: finance_title_charges_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_title_charges_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_title_charges_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_title_charges_id_seq OWNED BY public.finance_title_charges.id;


--
-- Name: finance_title_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_title_links (
    firm_id bigint NOT NULL,
    title_id bigint NOT NULL,
    contact_id bigint,
    legal_case_id bigint,
    CONSTRAINT finance_title_links_check CHECK (((contact_id IS NOT NULL) OR (legal_case_id IS NOT NULL)))
);


--
-- Name: finance_title_settlements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_title_settlements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    title_id bigint NOT NULL,
    entry_id bigint NOT NULL,
    principal_cents bigint NOT NULL,
    acrescimo_cents bigint DEFAULT 0 NOT NULL,
    desconto_cents bigint DEFAULT 0 NOT NULL,
    paid_on date NOT NULL,
    reversed_by_entry_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT finance_title_settlements_acrescimo_cents_check CHECK ((acrescimo_cents >= 0)),
    CONSTRAINT finance_title_settlements_check CHECK (((reversed_by_entry_id IS NULL) OR (reversed_by_entry_id <> entry_id))),
    CONSTRAINT finance_title_settlements_desconto_cents_check CHECK ((desconto_cents >= 0)),
    CONSTRAINT finance_title_settlements_principal_cents_check CHECK ((principal_cents > 0))
);


--
-- Name: finance_title_settlements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_title_settlements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_title_settlements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_title_settlements_id_seq OWNED BY public.finance_title_settlements.id;


--
-- Name: finance_titles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.finance_titles (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    kind text NOT NULL,
    category_id bigint NOT NULL,
    default_account_id bigint,
    description text NOT NULL,
    document_number character varying(40),
    issued_on date NOT NULL,
    due_on date NOT NULL,
    competence_month date NOT NULL,
    amount_cents bigint NOT NULL,
    status text DEFAULT 'aberto'::text NOT NULL,
    installment_group_id uuid,
    installment_index smallint,
    installment_total smallint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    cancellation_reason_encrypted text,
    CONSTRAINT finance_titles_amount_cents_check CHECK ((amount_cents > 0)),
    CONSTRAINT finance_titles_cancellation_reason_encrypted_check CHECK (((status = 'cancelado'::text) = (cancellation_reason_encrypted IS NOT NULL))),
    CONSTRAINT finance_titles_check CHECK ((((installment_group_id IS NULL) AND (installment_index IS NULL) AND (installment_total IS NULL)) OR ((installment_group_id IS NOT NULL) AND ((installment_index >= 1) AND (installment_index <= installment_total)) AND ((installment_total >= 2) AND (installment_total <= 60))))),
    CONSTRAINT finance_titles_competence_month_check CHECK ((EXTRACT(day FROM competence_month) = (1)::numeric)),
    CONSTRAINT finance_titles_document_number_check CHECK (((document_number IS NULL) OR ((length(btrim((document_number)::text)) >= 1) AND (length(btrim((document_number)::text)) <= 40)))),
    CONSTRAINT finance_titles_kind_check CHECK ((kind = ANY (ARRAY['pagar'::text, 'receber'::text]))),
    CONSTRAINT finance_titles_status_check CHECK ((status = ANY (ARRAY['aberto'::text, 'parcial'::text, 'quitado'::text, 'cancelado'::text])))
);


--
-- Name: finance_titles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.finance_titles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: finance_titles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.finance_titles_id_seq OWNED BY public.finance_titles.id;


--
-- Name: firm_memories; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_memories (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint,
    scope text NOT NULL,
    status text NOT NULL,
    content_encrypted text NOT NULL,
    proposed_by_agent text,
    approved_by_id bigint,
    approved_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    title_encrypted text NOT NULL,
    legal_case_id bigint,
    CONSTRAINT firm_memories_scope_check CHECK ((scope = ANY (ARRAY['firm'::text, 'personal'::text]))),
    CONSTRAINT firm_memories_status_check CHECK ((status = ANY (ARRAY['approved'::text, 'proposed'::text, 'rejected'::text])))
);


--
-- Name: firm_memories_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firm_memories_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firm_memories_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firm_memories_id_seq OWNED BY public.firm_memories.id;


--
-- Name: firm_security_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_security_policies (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    default_case_confidentiality_level character varying(20) DEFAULT 'confidencial'::character varying NOT NULL,
    default_vault_confidentiality_level character varying(20) DEFAULT 'normal'::character varying NOT NULL,
    idle_timeout_minutes integer,
    max_session_age_hours integer,
    require_2fa_for_admins boolean DEFAULT false NOT NULL,
    min_password_length integer DEFAULT 8 NOT NULL,
    require_password_complexity boolean DEFAULT false NOT NULL,
    anpd_notification_deadline_text character varying(255) DEFAULT '3 dias úteis (prazo referencial da ANPD — validar com advogado antes do lançamento)'::character varying NOT NULL,
    last_key_rotation_at timestamp with time zone,
    backups_note text,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    require_document_review boolean DEFAULT false NOT NULL,
    CONSTRAINT firm_security_policies_default_case_level_check CHECK (((default_case_confidentiality_level)::text = ANY ((ARRAY['normal'::character varying, 'confidencial'::character varying])::text[]))),
    CONSTRAINT firm_security_policies_default_vault_level_check CHECK (((default_vault_confidentiality_level)::text = ANY ((ARRAY['normal'::character varying, 'confidencial'::character varying])::text[])))
);


--
-- Name: firm_security_policies_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firm_security_policies_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firm_security_policies_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firm_security_policies_id_seq OWNED BY public.firm_security_policies.id;


--
-- Name: firm_site_themes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_site_themes (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    palette_key character varying(64) DEFAULT 'default'::character varying NOT NULL,
    primary_color character varying(7) DEFAULT '#1e2e45'::character varying NOT NULL,
    primary_deep_color character varying(7) DEFAULT '#172435'::character varying NOT NULL,
    accent_color character varying(7) DEFAULT '#9a9162'::character varying NOT NULL,
    accent_on_primary_color character varying(7) DEFAULT '#9e9566'::character varying NOT NULL,
    surface_color character varying(7) DEFAULT '#e8e9e1'::character varying NOT NULL,
    text_color character varying(7) DEFAULT '#3a3a38'::character varying NOT NULL,
    text_strong_color character varying(7) DEFAULT '#1a1a1a'::character varying NOT NULL,
    field_color character varying(7) DEFAULT '#022a3a'::character varying NOT NULL,
    muted_color character varying(7) DEFAULT '#777777'::character varying NOT NULL,
    font_pair_key character varying(64) DEFAULT 'dm_serif_dm_sans'::character varying NOT NULL,
    logo_path character varying(255),
    logo_mime_type character varying(64),
    logo_width integer,
    logo_height integer,
    favicon_path character varying(255),
    favicon_mime_type character varying(64),
    revision bigint DEFAULT 0 NOT NULL,
    updated_by bigint,
    updated_on character varying(32),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: firm_site_themes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firm_site_themes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firm_site_themes_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firm_site_themes_id_seq OWNED BY public.firm_site_themes.id;


--
-- Name: firm_tax_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_tax_profiles (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    simples_annex character varying(3) DEFAULT 'IV'::character varying NOT NULL,
    rbt12_override_cents bigint,
    rbt12_override_month date,
    iss_mode character varying(20) DEFAULT 'aliquota'::character varying NOT NULL,
    iss_rate_bps integer DEFAULT 500 NOT NULL,
    iss_fixed_per_professional_cents bigint DEFAULT 0 NOT NULL,
    iss_professionals_count integer DEFAULT 1 NOT NULL,
    presumption_bps integer DEFAULT 3200 NOT NULL,
    irpj_bps integer DEFAULT 1500 NOT NULL,
    irpj_additional_bps integer DEFAULT 1000 NOT NULL,
    irpj_additional_threshold_cents bigint DEFAULT 2000000 NOT NULL,
    csll_bps integer DEFAULT 900 NOT NULL,
    pis_bps integer DEFAULT 65 NOT NULL,
    cofins_bps integer DEFAULT 300 NOT NULL,
    das_due_day smallint DEFAULT 20 NOT NULL,
    darf_due_day smallint DEFAULT 25 NOT NULL,
    iss_due_day smallint DEFAULT 10 NOT NULL,
    withholding_defaults jsonb DEFAULT '{"orgao_publico": {"csrf_bps": 465, "irrf_bps": 150, "iss_retido": false}, "pessoa_fisica": {"csrf_bps": 0, "irrf_bps": 0, "iss_retido": false}, "pessoa_juridica": {"csrf_bps": 465, "irrf_bps": 150, "iss_retido": false}}'::jsonb NOT NULL,
    revision bigint DEFAULT 1 NOT NULL,
    updated_by_user_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT firm_tax_profiles_amounts_check CHECK (((iss_fixed_per_professional_cents >= 0) AND (irpj_additional_threshold_cents >= 0) AND ((iss_professionals_count >= 0) AND (iss_professionals_count <= 1000)))),
    CONSTRAINT firm_tax_profiles_annex_check CHECK (((simples_annex)::text = ANY ((ARRAY['III'::character varying, 'IV'::character varying, 'V'::character varying])::text[]))),
    CONSTRAINT firm_tax_profiles_due_days_check CHECK ((((das_due_day >= 1) AND (das_due_day <= 31)) AND ((darf_due_day >= 1) AND (darf_due_day <= 31)) AND ((iss_due_day >= 1) AND (iss_due_day <= 31)))),
    CONSTRAINT firm_tax_profiles_iss_mode_check CHECK (((iss_mode)::text = ANY ((ARRAY['aliquota'::character varying, 'fixo_profissional'::character varying])::text[]))),
    CONSTRAINT firm_tax_profiles_rates_check CHECK ((((iss_rate_bps >= 0) AND (iss_rate_bps <= 500)) AND ((presumption_bps >= 0) AND (presumption_bps <= 10000)) AND ((irpj_bps >= 0) AND (irpj_bps <= 10000)) AND ((irpj_additional_bps >= 0) AND (irpj_additional_bps <= 10000)) AND ((csll_bps >= 0) AND (csll_bps <= 10000)) AND ((pis_bps >= 0) AND (pis_bps <= 10000)) AND ((cofins_bps >= 0) AND (cofins_bps <= 10000)))),
    CONSTRAINT firm_tax_profiles_rbt12_check CHECK ((((rbt12_override_cents IS NULL) AND (rbt12_override_month IS NULL)) OR ((rbt12_override_cents >= 0) AND (rbt12_override_month IS NOT NULL) AND (EXTRACT(day FROM rbt12_override_month) = (1)::numeric)))),
    CONSTRAINT firm_tax_profiles_revision_check CHECK ((revision >= 1))
);


--
-- Name: firm_tax_profiles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firm_tax_profiles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firm_tax_profiles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firm_tax_profiles_id_seq OWNED BY public.firm_tax_profiles.id;


--
-- Name: firm_user; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_user (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    profile_id bigint NOT NULL,
    active boolean DEFAULT true NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    removed_at timestamp(6) without time zone,
    last_assigned_at timestamp with time zone,
    supervision_kind text,
    supervisor_membership_id bigint,
    profile_name text NOT NULL,
    rate_band_id bigint NOT NULL,
    default_hourly_rate_cents bigint,
    vinculo text DEFAULT 'empregado'::text NOT NULL,
    status character varying(20) DEFAULT 'ativo'::character varying NOT NULL,
    invited_by_user_id bigint,
    invited_at timestamp with time zone,
    invite_expires_at timestamp with time zone,
    invite_token_hash character varying(64),
    accepted_at timestamp with time zone,
    suspended_at timestamp with time zone,
    suspended_by_user_id bigint,
    suspension_reason text,
    last_accessed_at timestamp with time zone,
    revision bigint DEFAULT 1 NOT NULL,
    CONSTRAINT firm_user_check CHECK (((supervisor_membership_id IS NULL) OR ((supervisor_membership_id <> id) AND (supervision_kind IS NOT NULL)))),
    CONSTRAINT firm_user_check1 CHECK (((profile_name = 'SupervisedLawyer'::text) = (supervision_kind IS NOT NULL))),
    CONSTRAINT firm_user_default_hourly_rate_cents_check CHECK (((default_hourly_rate_cents IS NULL) OR ((default_hourly_rate_cents >= 0) AND (default_hourly_rate_cents <= '1000000000000'::bigint)))),
    CONSTRAINT firm_user_status_check CHECK (((status)::text = ANY ((ARRAY['convidado'::character varying, 'ativo'::character varying, 'suspenso'::character varying, 'removido'::character varying])::text[]))),
    CONSTRAINT firm_user_supervision_kind_check CHECK ((supervision_kind = ANY (ARRAY['estagiario'::text, 'advogado_supervisionado'::text]))),
    CONSTRAINT firm_user_vinculo_check CHECK ((vinculo = ANY (ARRAY['socio'::text, 'associado'::text, 'empregado'::text, 'autonomo'::text])))
);


--
-- Name: firm_user_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firm_user_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firm_user_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firm_user_id_seq OWNED BY public.firm_user.id;


--
-- Name: firm_user_practice_areas; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firm_user_practice_areas (
    firm_id bigint NOT NULL,
    firm_user_id bigint NOT NULL,
    practice_area character varying(16) NOT NULL,
    CONSTRAINT firm_user_practice_areas_practice_area_check CHECK (((practice_area)::text = ANY ((ARRAY['civel'::character varying, 'trabalhista'::character varying, 'previdenciario'::character varying, 'criminal'::character varying, 'familia'::character varying, 'tributario'::character varying, 'empresarial'::character varying, 'consumidor'::character varying, 'outro'::character varying])::text[])))
);


--
-- Name: firms; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firms (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    slug character varying(255) NOT NULL,
    domain character varying(255),
    oab_registration character varying(255),
    address character varying(255),
    phone character varying(255),
    whatsapp_number character varying(255),
    faq_items json DEFAULT '[]'::json NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    proposal_default_uf character varying(2),
    public_site_identity jsonb,
    crm_auto_distribution_enabled boolean DEFAULT false NOT NULL,
    legal_form text DEFAULT 'sociedade'::text NOT NULL,
    tax_regime text DEFAULT 'simples_nacional'::text NOT NULL,
    revenue_recognition text DEFAULT 'caixa'::text NOT NULL,
    iss_fixo boolean DEFAULT false NOT NULL,
    iss_retention_bps integer DEFAULT 0 NOT NULL,
    finance_tax_proceeding_open boolean DEFAULT false NOT NULL,
    finance_tax_proceeding_note_encrypted text,
    finance_tax_proceeding_updated_by bigint,
    boleto_liberado boolean DEFAULT false NOT NULL,
    boleto_confirmed_on date,
    boleto_confirmation_reference character varying(120),
    boleto_settings_verified_on date,
    boleto_settings_reference character varying(120),
    boleto_dashboard_verified_on date,
    boleto_dashboard_reference character varying(120),
    boleto_serasa_verified_on date,
    boleto_serasa_reference character varying(120),
    CONSTRAINT firms_boleto_attestation_reference_check CHECK ((((boleto_confirmation_reference IS NULL) OR ((length(btrim((boleto_confirmation_reference)::text)) >= 1) AND (length(btrim((boleto_confirmation_reference)::text)) <= 120))) AND ((boleto_settings_reference IS NULL) OR ((length(btrim((boleto_settings_reference)::text)) >= 1) AND (length(btrim((boleto_settings_reference)::text)) <= 120))) AND ((boleto_dashboard_reference IS NULL) OR ((length(btrim((boleto_dashboard_reference)::text)) >= 1) AND (length(btrim((boleto_dashboard_reference)::text)) <= 120))) AND ((boleto_serasa_reference IS NULL) OR ((length(btrim((boleto_serasa_reference)::text)) >= 1) AND (length(btrim((boleto_serasa_reference)::text)) <= 120))))),
    CONSTRAINT firms_boleto_gate_check CHECK (((NOT boleto_liberado) OR ((boleto_confirmed_on IS NOT NULL) AND (boleto_confirmation_reference IS NOT NULL) AND (boleto_settings_verified_on IS NOT NULL) AND (boleto_settings_reference IS NOT NULL) AND (boleto_dashboard_verified_on IS NOT NULL) AND (boleto_dashboard_reference IS NOT NULL) AND (boleto_serasa_verified_on IS NOT NULL) AND (boleto_serasa_reference IS NOT NULL)))),
    CONSTRAINT firms_boleto_reference_check CHECK (((boleto_confirmation_reference IS NULL) OR ((length(btrim((boleto_confirmation_reference)::text)) >= 1) AND (length(btrim((boleto_confirmation_reference)::text)) <= 120)))),
    CONSTRAINT firms_finance_autonomous_cash_check CHECK (((legal_form <> 'autonomo_pf'::text) OR (revenue_recognition = 'caixa'::text))),
    CONSTRAINT firms_finance_tax_form_check CHECK (((tax_regime = 'carne_leao'::text) = (legal_form = 'autonomo_pf'::text))),
    CONSTRAINT firms_iss_retention_bps_check CHECK (((iss_retention_bps >= 0) AND (iss_retention_bps <= 10000))),
    CONSTRAINT firms_legal_form_check CHECK ((legal_form = ANY (ARRAY['autonomo_pf'::text, 'sociedade'::text, 'sociedade_unipessoal'::text]))),
    CONSTRAINT firms_revenue_recognition_check CHECK ((revenue_recognition = ANY (ARRAY['caixa'::text, 'competencia'::text]))),
    CONSTRAINT firms_tax_regime_check CHECK ((tax_regime = ANY (ARRAY['simples_nacional'::text, 'lucro_presumido'::text, 'lucro_real'::text, 'carne_leao'::text])))
);


--
-- Name: firms_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.firms_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: firms_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.firms_id_seq OWNED BY public.firms.id;


--
-- Name: follow_ups; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.follow_ups (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    opportunity_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    sequence smallint NOT NULL,
    due_on date NOT NULL,
    status character varying(9) DEFAULT 'pending'::character varying NOT NULL,
    cancel_reason character varying(11),
    responsible_member_id bigint,
    reminded_at timestamp with time zone,
    done_by_id bigint,
    done_at timestamp with time zone,
    cancelled_by_id bigint,
    cancelled_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT follow_ups_cancel_reason_check CHECK (((cancel_reason)::text = ANY ((ARRAY['replied'::character varying, 'lost'::character varying, 'won'::character varying, 'manual'::character varying, 'case_opened'::character varying, 'merged'::character varying])::text[]))),
    CONSTRAINT follow_ups_check CHECK ((((status)::text <> 'due'::text) OR (reminded_at IS NOT NULL))),
    CONSTRAINT follow_ups_check1 CHECK ((((status)::text = 'done'::text) = (done_at IS NOT NULL))),
    CONSTRAINT follow_ups_check2 CHECK (((done_at IS NULL) = (done_by_id IS NULL))),
    CONSTRAINT follow_ups_check3 CHECK ((((status)::text = 'cancelled'::text) = (cancel_reason IS NOT NULL))),
    CONSTRAINT follow_ups_check4 CHECK ((((status)::text = 'cancelled'::text) = (cancelled_at IS NOT NULL))),
    CONSTRAINT follow_ups_check5 CHECK (((NOT ((cancel_reason)::text IS DISTINCT FROM 'manual'::text)) = (cancelled_by_id IS NOT NULL))),
    CONSTRAINT follow_ups_sequence_check CHECK (((sequence >= 1) AND (sequence <= 3))),
    CONSTRAINT follow_ups_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'due'::character varying, 'done'::character varying, 'cancelled'::character varying])::text[])))
);


--
-- Name: follow_ups_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.follow_ups ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.follow_ups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: funnel_stages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.funnel_stages (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    name character varying(80) NOT NULL,
    "position" integer NOT NULL,
    kind character varying(4) NOT NULL,
    lawyer_only boolean DEFAULT true NOT NULL,
    CONSTRAINT funnel_stages_check CHECK ((((kind)::text = 'open'::text) OR lawyer_only)),
    CONSTRAINT funnel_stages_kind_check CHECK (((kind)::text = ANY ((ARRAY['open'::character varying, 'won'::character varying, 'lost'::character varying])::text[]))),
    CONSTRAINT funnel_stages_name_check CHECK ((length(btrim((name)::text)) > 0)),
    CONSTRAINT funnel_stages_position_check CHECK (("position" >= 0))
);


--
-- Name: funnel_stages_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.funnel_stages ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.funnel_stages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: hearings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.hearings (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    responsible_user_id bigint,
    created_by_id bigint,
    hearing_type character varying(255) NOT NULL,
    starts_at timestamp(6) without time zone NOT NULL,
    ends_at timestamp(6) without time zone,
    mode character varying(255) NOT NULL,
    location character varying(500),
    link character varying(500),
    status character varying(255) DEFAULT 'scheduled'::character varying NOT NULL,
    outcome_notes text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: hearings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.hearings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: hearings_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.hearings_id_seq OWNED BY public.hearings.id;


--
-- Name: in_app_notifications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.in_app_notifications (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    kind character varying(64) NOT NULL,
    title character varying(255) NOT NULL,
    body text NOT NULL,
    link_url character varying(255),
    read_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: in_app_notifications_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.in_app_notifications_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: in_app_notifications_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.in_app_notifications_id_seq OWNED BY public.in_app_notifications.id;


--
-- Name: intake_checklist_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.intake_checklist_items (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    checklist_id bigint NOT NULL,
    "position" integer NOT NULL,
    label character varying(120) NOT NULL,
    required boolean NOT NULL,
    kind character varying(9) NOT NULL,
    status character varying(10) DEFAULT 'pendente'::character varying NOT NULL,
    waiver_reason character varying(160),
    status_member_id bigint NOT NULL,
    status_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT intake_checklist_items_check CHECK (
CASE
    WHEN ((status)::text = 'dispensado'::text) THEN ((waiver_reason IS NOT NULL) AND (length(btrim((waiver_reason)::text)) > 0))
    ELSE (waiver_reason IS NULL)
END),
    CONSTRAINT intake_checklist_items_kind_check CHECK (((kind)::text = ANY ((ARRAY['documento'::character varying, 'tarefa'::character varying])::text[]))),
    CONSTRAINT intake_checklist_items_label_check CHECK ((length(btrim((label)::text)) > 0)),
    CONSTRAINT intake_checklist_items_position_check CHECK (("position" > 0)),
    CONSTRAINT intake_checklist_items_status_check CHECK (((status)::text = ANY ((ARRAY['pendente'::character varying, 'recebido'::character varying, 'dispensado'::character varying])::text[])))
);


--
-- Name: intake_checklist_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.intake_checklist_items ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.intake_checklist_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: intake_checklist_templates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.intake_checklist_templates (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    name character varying(80) NOT NULL,
    practice_area character varying(16),
    items jsonb NOT NULL,
    seed_key text,
    CONSTRAINT intake_checklist_templates_items_check CHECK (((jsonb_typeof(items) = 'array'::text) AND ((jsonb_array_length(items) >= 1) AND (jsonb_array_length(items) <= 30)))),
    CONSTRAINT intake_checklist_templates_name_check CHECK ((length(btrim((name)::text)) > 0)),
    CONSTRAINT intake_checklist_templates_practice_area_check CHECK (((practice_area)::text = ANY ((ARRAY['civel'::character varying, 'trabalhista'::character varying, 'previdenciario'::character varying, 'criminal'::character varying, 'familia'::character varying, 'tributario'::character varying, 'empresarial'::character varying, 'consumidor'::character varying, 'outro'::character varying])::text[])))
);


--
-- Name: intake_checklist_templates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.intake_checklist_templates ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.intake_checklist_templates_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: intake_checklists; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.intake_checklists (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    opportunity_id bigint NOT NULL,
    template_id bigint NOT NULL,
    name character varying(80) NOT NULL
);


--
-- Name: intake_checklists_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.intake_checklists ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.intake_checklists_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: invoice_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.invoice_items (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    invoice_id bigint NOT NULL,
    kind text NOT NULL,
    time_entry_id bigint,
    description text NOT NULL,
    quantity_minutes integer,
    amount_cents bigint NOT NULL,
    billing_mode_snapshot text DEFAULT 'por_hora'::text NOT NULL,
    mask_rates_snapshot boolean DEFAULT false NOT NULL,
    reservation_active boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    legal_case_id_snapshot bigint,
    case_number_snapshot text,
    minutes_snapshot integer,
    worked_on_snapshot date,
    rate_cents_snapshot bigint,
    band_code_snapshot text,
    member_name_snapshot text,
    case_expense_id bigint,
    CONSTRAINT invoice_items_amount_cents_check CHECK ((amount_cents >= 0)),
    CONSTRAINT invoice_items_billing_mode_snapshot_check CHECK ((billing_mode_snapshot = ANY (ARRAY['por_hora'::text, 'fixo'::text, 'mensal'::text, 'blended'::text]))),
    CONSTRAINT invoice_items_kind_check CHECK ((kind = ANY (ARRAY['tempo'::text, 'manual'::text, 'despesa'::text]))),
    CONSTRAINT invoice_items_quantity_minutes_check CHECK (((quantity_minutes IS NULL) OR ((quantity_minutes >= 1) AND (quantity_minutes <= 1440)))),
    CONSTRAINT invoice_items_snapshot_minutes_check CHECK (((minutes_snapshot IS NULL) OR ((minutes_snapshot >= 1) AND (minutes_snapshot <= 1440)))),
    CONSTRAINT invoice_items_source_check CHECK ((((kind = 'tempo'::text) AND (time_entry_id IS NOT NULL) AND (case_expense_id IS NULL) AND (quantity_minutes IS NOT NULL)) OR ((kind = 'manual'::text) AND (time_entry_id IS NULL) AND (case_expense_id IS NULL) AND (quantity_minutes IS NULL) AND (reservation_active = false) AND (amount_cents > 0)) OR ((kind = 'despesa'::text) AND (time_entry_id IS NULL) AND (case_expense_id IS NOT NULL) AND (quantity_minutes IS NULL) AND (reservation_active = false) AND (amount_cents > 0))))
);


--
-- Name: invoice_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.invoice_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: invoice_items_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.invoice_items_id_seq OWNED BY public.invoice_items.id;


--
-- Name: invoices; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.invoices (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    client_contact_id bigint NOT NULL,
    status text DEFAULT 'rascunho'::text NOT NULL,
    invoice_number text,
    issued_on date,
    due_on date,
    competence_month date NOT NULL,
    service_description text,
    free_text_encrypted text,
    public_body_payer boolean DEFAULT false NOT NULL,
    gross_cents bigint DEFAULT 0 NOT NULL,
    irrf_cents bigint DEFAULT 0 NOT NULL,
    csrf_cents bigint DEFAULT 0 NOT NULL,
    iss_cents bigint DEFAULT 0 NOT NULL,
    net_cents bigint DEFAULT 0 NOT NULL,
    csrf_cumulative_cents bigint DEFAULT 0 NOT NULL,
    nsfe_number text,
    nsfe_issued_on date,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    receivable_title_id bigint,
    cancellation_txid bigint,
    nsfe_xml_encrypted text,
    expense_cents bigint DEFAULT 0 NOT NULL,
    expense_receivable_title_id bigint,
    cancellation_reason_encrypted text,
    CONSTRAINT invoices_cancellation_reason_encrypted_check CHECK (((status = 'cancelada'::text) = (cancellation_reason_encrypted IS NOT NULL))),
    CONSTRAINT invoices_check CHECK ((((status = 'rascunho'::text) AND (invoice_number IS NULL) AND (issued_on IS NULL) AND (due_on IS NULL)) OR ((status = ANY (ARRAY['emitida'::text, 'cancelada'::text])) AND (invoice_number IS NOT NULL) AND (issued_on IS NOT NULL) AND (due_on IS NOT NULL)))),
    CONSTRAINT invoices_check2 CHECK (((nsfe_issued_on IS NULL) OR (nsfe_number IS NOT NULL))),
    CONSTRAINT invoices_competence_month_check CHECK ((EXTRACT(day FROM competence_month) = (1)::numeric)),
    CONSTRAINT invoices_csrf_cents_check CHECK ((csrf_cents >= 0)),
    CONSTRAINT invoices_csrf_cumulative_cents_check CHECK ((csrf_cumulative_cents >= 0)),
    CONSTRAINT invoices_expense_cents_check CHECK ((expense_cents >= 0)),
    CONSTRAINT invoices_gross_cents_check CHECK ((gross_cents >= 0)),
    CONSTRAINT invoices_irrf_cents_check CHECK ((irrf_cents >= 0)),
    CONSTRAINT invoices_iss_cents_check CHECK ((iss_cents >= 0)),
    CONSTRAINT invoices_net_cents_check CHECK ((net_cents >= 0)),
    CONSTRAINT invoices_status_check CHECK ((status = ANY (ARRAY['rascunho'::text, 'emitida'::text, 'cancelada'::text]))),
    CONSTRAINT invoices_status_receivable_titles_check CHECK ((((status = 'rascunho'::text) AND (receivable_title_id IS NULL) AND (expense_receivable_title_id IS NULL)) OR ((status = ANY (ARRAY['emitida'::text, 'cancelada'::text])) AND ((receivable_title_id IS NOT NULL) OR (expense_receivable_title_id IS NOT NULL)))))
);


--
-- Name: invoices_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.invoices_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: invoices_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.invoices_id_seq OWNED BY public.invoices.id;


--
-- Name: job_batch_jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.job_batch_jobs (
    batch_id character varying(36) NOT NULL,
    job_id character varying(36) NOT NULL,
    status character varying(16) NOT NULL
);


--
-- Name: job_batches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.job_batches (
    id character varying(36) NOT NULL,
    name character varying(255),
    total_jobs integer NOT NULL,
    pending_jobs integer NOT NULL,
    failed_jobs integer NOT NULL,
    options text NOT NULL,
    created_at timestamp(6) without time zone NOT NULL,
    cancelled_at timestamp(6) without time zone,
    finished_at timestamp(6) without time zone
);


--
-- Name: jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.jobs (
    id bigint NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    reserved_at timestamp(6) without time zone,
    available_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone NOT NULL
);


--
-- Name: jobs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: jobs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.jobs_id_seq OWNED BY public.jobs.id;


--
-- Name: legal_cases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.legal_cases (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint,
    responsible_user_id bigint,
    case_number character varying(255),
    title character varying(255) NOT NULL,
    practice_area character varying(255),
    court character varying(255),
    is_sealed boolean DEFAULT false NOT NULL,
    status character varying(255) NOT NULL,
    contracted_fee_cents bigint,
    currency character varying(255) DEFAULT 'BRL'::character varying NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    case_type character varying(255) DEFAULT 'judicial'::character varying NOT NULL,
    court_unit character varying(255),
    district character varying(255),
    state character varying(2),
    instance character varying(255),
    phase character varying(255),
    subject character varying(255),
    opposing_party character varying(255),
    cause_value_cents bigint,
    opened_on date,
    closed_on date,
    description text,
    sealed_text text,
    case_number_index character varying(64),
    strict_seal boolean DEFAULT false NOT NULL,
    secrecy_lifted_on date,
    secrecy_lift_decision text,
    enforcement_kind character varying(30),
    unsuccessful_attempt_known_on date,
    prescription_years integer,
    plaintiff_pending_since date,
    portal_enabled boolean DEFAULT false NOT NULL,
    portal_status_summary_encrypted text,
    secrecy_lifted_by_user_id bigint,
    confidentiality_level character varying(20) DEFAULT 'normal'::character varying NOT NULL,
    outcome character varying(32),
    outcome_at date,
    outcome_amount_cents bigint,
    revision bigint DEFAULT 1 NOT NULL,
    CONSTRAINT legal_cases_confidentiality_level_check CHECK (((confidentiality_level)::text = ANY ((ARRAY['normal'::character varying, 'confidencial'::character varying, 'sigiloso'::character varying])::text[]))),
    CONSTRAINT legal_cases_outcome_amount_check CHECK (((outcome_amount_cents IS NULL) OR (outcome_amount_cents >= 0))),
    CONSTRAINT legal_cases_outcome_check CHECK (((outcome IS NULL) OR ((outcome)::text = ANY ((ARRAY['procedente'::character varying, 'parcialmente_procedente'::character varying, 'improcedente'::character varying, 'acordo'::character varying, 'desistencia'::character varying, 'extinto_sem_merito'::character varying, 'outro'::character varying])::text[])))),
    CONSTRAINT legal_cases_outcome_complete_check CHECK ((((outcome IS NULL) AND (outcome_at IS NULL) AND (outcome_amount_cents IS NULL)) OR ((outcome IS NOT NULL) AND (outcome_at IS NOT NULL)))),
    CONSTRAINT legal_cases_sealed_never_portal_check CHECK ((NOT (is_sealed AND portal_enabled))),
    CONSTRAINT legal_cases_strict_seal_needs_seal CHECK (((NOT strict_seal) OR is_sealed))
);


--
-- Name: legal_cases_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.legal_cases_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: legal_cases_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.legal_cases_id_seq OWNED BY public.legal_cases.id;


--
-- Name: lgpd_governance_records; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.lgpd_governance_records (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    dpo_name character varying(255),
    dpo_email character varying(255),
    dpo_phone character varying(50),
    ripd_vault_document_id bigint,
    ripd_version character varying(64),
    ripd_date date,
    last_reviewed_on date,
    reviewed_by_user_id bigint,
    notes_encrypted text,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: lgpd_governance_records_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.lgpd_governance_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: lgpd_governance_records_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.lgpd_governance_records_id_seq OWNED BY public.lgpd_governance_records.id;


--
-- Name: login_attempts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.login_attempts (
    id bigint NOT NULL,
    email_hash character varying(64) NOT NULL,
    failed_attempts integer DEFAULT 0 NOT NULL,
    locked_until timestamp with time zone,
    last_failed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: login_attempts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.login_attempts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: login_attempts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.login_attempts_id_seq OWNED BY public.login_attempts.id;


--
-- Name: member_oab_registrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.member_oab_registrations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    user_id bigint NOT NULL,
    number character varying(16) NOT NULL,
    state character varying(2) NOT NULL,
    kind character varying(20) NOT NULL,
    active boolean DEFAULT true NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: member_oab_registrations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.member_oab_registrations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: member_oab_registrations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.member_oab_registrations_id_seq OWNED BY public.member_oab_registrations.id;


--
-- Name: migrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.migrations (
    id integer NOT NULL,
    migration character varying(255) NOT NULL,
    batch integer NOT NULL
);


--
-- Name: migrations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.migrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: migrations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.migrations_id_seq OWNED BY public.migrations.id;


--
-- Name: opportunities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.opportunities (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    stage_id bigint NOT NULL,
    title character varying(80) NOT NULL,
    practice_area character varying(16) DEFAULT 'outro'::character varying NOT NULL,
    responsible_member_id bigint,
    status character varying(4) DEFAULT 'open'::character varying NOT NULL,
    won_at timestamp with time zone,
    lost_at timestamp with time zone,
    loss_reason character varying(24),
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    assistant_membership_id bigint,
    CONSTRAINT opportunities_check CHECK ((((status)::text = 'won'::text) = (won_at IS NOT NULL))),
    CONSTRAINT opportunities_check1 CHECK ((((status)::text = 'lost'::text) = (lost_at IS NOT NULL))),
    CONSTRAINT opportunities_check2 CHECK ((((status)::text = 'lost'::text) = (loss_reason IS NOT NULL))),
    CONSTRAINT opportunities_check3 CHECK (((assistant_membership_id IS NULL) OR (responsible_member_id IS NOT NULL))),
    CONSTRAINT opportunities_loss_reason_check CHECK (((loss_reason)::text = ANY ((ARRAY['preco'::character varying, 'concorrencia'::character varying, 'fora_do_escopo'::character varying, 'conflito_interesses'::character varying, 'sem_retorno'::character varying, 'desistencia'::character varying, 'outro'::character varying])::text[]))),
    CONSTRAINT opportunities_practice_area_check CHECK (((practice_area)::text = ANY ((ARRAY['civel'::character varying, 'trabalhista'::character varying, 'previdenciario'::character varying, 'criminal'::character varying, 'familia'::character varying, 'tributario'::character varying, 'empresarial'::character varying, 'consumidor'::character varying, 'outro'::character varying])::text[]))),
    CONSTRAINT opportunities_status_check CHECK (((status)::text = ANY ((ARRAY['open'::character varying, 'won'::character varying, 'lost'::character varying])::text[]))),
    CONSTRAINT opportunities_title_check CHECK ((length(btrim((title)::text)) > 0))
);


--
-- Name: opportunities_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.opportunities ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.opportunities_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: opportunity_opposing_parties; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.opportunity_opposing_parties (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    opportunity_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    name_key text NOT NULL,
    document text,
    document_index character(64),
    CONSTRAINT opportunity_opposing_parties_check CHECK (((document IS NULL) = (document_index IS NULL))),
    CONSTRAINT opportunity_opposing_parties_name_check CHECK ((length(btrim((name)::text)) > 0)),
    CONSTRAINT opportunity_opposing_parties_name_key_check CHECK ((length(name_key) > 0))
);


--
-- Name: opportunity_opposing_parties_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.opportunity_opposing_parties ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.opportunity_opposing_parties_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: payment_event_tasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_event_tasks (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    provider text NOT NULL,
    provider_payment_id text NOT NULL,
    task_kind text NOT NULL,
    task_id bigint NOT NULL,
    charge_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: payment_event_tasks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.payment_event_tasks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: payment_event_tasks_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.payment_event_tasks_id_seq OWNED BY public.payment_event_tasks.id;


--
-- Name: payment_provider_connections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_provider_connections (
    id bigint NOT NULL,
    public_id uuid DEFAULT gen_random_uuid() NOT NULL,
    firm_id bigint NOT NULL,
    provider text NOT NULL,
    environment text NOT NULL,
    credentials_encrypted text NOT NULL,
    webhook_token_encrypted text NOT NULL,
    settlement_account_id bigint NOT NULL,
    status text DEFAULT 'active'::text NOT NULL,
    created_by bigint NOT NULL,
    credentials_updated_at timestamp with time zone DEFAULT now() NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    provider_account_id text,
    credential_version bigint DEFAULT 1 NOT NULL,
    CONSTRAINT payment_provider_connections_credential_version_check CHECK ((credential_version > 0)),
    CONSTRAINT payment_provider_connections_environment_check CHECK ((environment = ANY (ARRAY['sandbox'::text, 'producao'::text]))),
    CONSTRAINT payment_provider_connections_provider_check CHECK ((provider = ANY (ARRAY['asaas'::text, 'efi'::text]))),
    CONSTRAINT payment_provider_connections_status_check CHECK ((status = ANY (ARRAY['active'::text, 'disconnected'::text])))
);


--
-- Name: payment_provider_connections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.payment_provider_connections_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: payment_provider_connections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.payment_provider_connections_id_seq OWNED BY public.payment_provider_connections.id;


--
-- Name: payment_secret_reveals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_secret_reveals (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    firm_id bigint NOT NULL,
    connection_id bigint NOT NULL,
    actor_user_id bigint NOT NULL,
    secret_encrypted text NOT NULL,
    expires_at timestamp with time zone DEFAULT (now() + '00:10:00'::interval) NOT NULL,
    consumed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: payment_webhook_inbox; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_webhook_inbox (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    connection_id bigint NOT NULL,
    provider text NOT NULL,
    provider_event_id text NOT NULL,
    payload_encrypted text NOT NULL,
    status text DEFAULT 'pendente'::text NOT NULL,
    attempts smallint DEFAULT 0 NOT NULL,
    last_error_code text,
    next_attempt_at timestamp with time zone DEFAULT now() NOT NULL,
    received_at timestamp with time zone DEFAULT now() NOT NULL,
    processed_at timestamp with time zone,
    charge_id bigint,
    processing_lease_until timestamp with time zone,
    claim_token uuid,
    CONSTRAINT payment_webhook_inbox_attempts_check CHECK (((attempts >= 0) AND (attempts <= 8))),
    CONSTRAINT payment_webhook_inbox_provider_check CHECK ((provider = ANY (ARRAY['asaas'::text, 'efi'::text]))),
    CONSTRAINT payment_webhook_inbox_status_check CHECK ((status = ANY (ARRAY['pendente'::text, 'processando'::text, 'processado'::text, 'ignorado'::text, 'requer_conciliacao'::text, 'erro'::text])))
);


--
-- Name: payment_webhook_inbox_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.payment_webhook_inbox_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: payment_webhook_inbox_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.payment_webhook_inbox_id_seq OWNED BY public.payment_webhook_inbox.id;


--
-- Name: permissions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.permissions (
    id bigint NOT NULL,
    key character varying(255) NOT NULL,
    area character varying(255) NOT NULL,
    description character varying(255) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: permissions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.permissions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: permissions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.permissions_id_seq OWNED BY public.permissions.id;


--
-- Name: portal_accesses; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.portal_accesses (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    status character varying(32) DEFAULT 'convidado'::character varying NOT NULL,
    invited_by_id bigint,
    invited_at timestamp(6) without time zone,
    activated_at timestamp(6) without time zone,
    suspended_at timestamp(6) without time zone,
    revoked_at timestamp(6) without time zone,
    last_login_at timestamp(6) without time zone,
    legal_basis character varying(32) DEFAULT 'lgpd_7_v'::character varying NOT NULL,
    privacy_notice_version character varying(32),
    privacy_acknowledged_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT portal_accesses_status_check CHECK (((status)::text = ANY ((ARRAY['convidado'::character varying, 'ativo'::character varying, 'suspenso'::character varying, 'revogado'::character varying])::text[])))
);


--
-- Name: portal_accesses_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.portal_accesses_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: portal_accesses_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.portal_accesses_id_seq OWNED BY public.portal_accesses.id;


--
-- Name: portal_audit_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.portal_audit_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint,
    legal_case_id bigint,
    actor_user_id bigint,
    action character varying(100) NOT NULL,
    ip_address_encrypted text,
    user_agent_encrypted text,
    metadata json DEFAULT '{}'::json NOT NULL,
    created_at timestamp(6) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: portal_audit_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.portal_audit_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: portal_audit_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.portal_audit_logs_id_seq OWNED BY public.portal_audit_logs.id;


--
-- Name: portal_login_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.portal_login_tokens (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    email_hash character varying(64) NOT NULL,
    magic_token_hash character varying(64) NOT NULL,
    otp_code_hash character varying(64) NOT NULL,
    attempt_count integer DEFAULT 0 NOT NULL,
    expires_at timestamp(6) without time zone NOT NULL,
    consumed_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: portal_login_tokens_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.portal_login_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: portal_login_tokens_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.portal_login_tokens_id_seq OWNED BY public.portal_login_tokens.id;


--
-- Name: portal_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.portal_sessions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint NOT NULL,
    token_hash character varying(64) NOT NULL,
    ip_address_encrypted text,
    user_agent_encrypted text,
    last_activity_at timestamp(6) without time zone NOT NULL,
    expires_at timestamp(6) without time zone NOT NULL,
    revoked_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: portal_sessions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.portal_sessions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: portal_sessions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.portal_sessions_id_seq OWNED BY public.portal_sessions.id;


--
-- Name: process_monitors; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.process_monitors (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    cnj_number_encrypted text NOT NULL,
    tribunal character varying(8) NOT NULL,
    provider character varying(20) NOT NULL,
    active boolean DEFAULT true NOT NULL,
    last_checked_at timestamp with time zone,
    last_error character varying(40),
    consecutive_failures integer DEFAULT 0 NOT NULL,
    created_by_user_id bigint,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT process_monitors_failures_check CHECK ((consecutive_failures >= 0))
);


--
-- Name: process_monitors_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.process_monitors_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: process_monitors_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.process_monitors_id_seq OWNED BY public.process_monitors.id;


--
-- Name: process_movements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.process_movements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    monitor_id bigint NOT NULL,
    source character varying(20) NOT NULL,
    source_movement_id character varying(160) NOT NULL,
    occurred_at timestamp with time zone NOT NULL,
    code character varying(40),
    description_encrypted text NOT NULL,
    raw_sha256 character varying(64) NOT NULL,
    status character varying(8) DEFAULT 'nova'::character varying NOT NULL,
    read_by_user_id bigint,
    triaged_by_user_id bigint,
    handled_at timestamp with time zone,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT process_movements_sha256_check CHECK ((char_length((raw_sha256)::text) = 64)),
    CONSTRAINT process_movements_status_check CHECK (((status)::text = ANY ((ARRAY['nova'::character varying, 'lida'::character varying, 'triada'::character varying])::text[])))
);


--
-- Name: process_movements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.process_movements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: process_movements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.process_movements_id_seq OWNED BY public.process_movements.id;


--
-- Name: profile_permission; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.profile_permission (
    id bigint NOT NULL,
    profile_id bigint NOT NULL,
    permission_id bigint NOT NULL
);


--
-- Name: profile_permission_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.profile_permission_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: profile_permission_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.profile_permission_id_seq OWNED BY public.profile_permission.id;


--
-- Name: profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.profiles (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    label_pt character varying(255) NOT NULL,
    description character varying(255) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: profiles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.profiles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: profiles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.profiles_id_seq OWNED BY public.profiles.id;


--
-- Name: proposal_templates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.proposal_templates (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    name character varying(100) NOT NULL,
    practice_area text,
    defaults text NOT NULL,
    currency character(3) DEFAULT 'BRL'::bpchar NOT NULL,
    CONSTRAINT proposal_templates_currency_check CHECK ((currency = 'BRL'::bpchar))
);


--
-- Name: proposal_templates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.proposal_templates_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: proposal_templates_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.proposal_templates_id_seq OWNED BY public.proposal_templates.id;


--
-- Name: proposals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.proposals (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    opportunity_id bigint NOT NULL,
    series_id bigint,
    version integer DEFAULT 1 NOT NULL,
    created_by bigint NOT NULL,
    status text DEFAULT 'draft'::text NOT NULL,
    currency character(3) DEFAULT 'BRL'::bpchar NOT NULL,
    terms text NOT NULL,
    issuance text,
    sent_on date,
    valid_until date,
    resolved_on date,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT proposals_check CHECK ((((version = 1) AND (series_id IS NULL)) OR ((version > 1) AND (series_id IS NOT NULL)))),
    CONSTRAINT proposals_check1 CHECK ((((status = 'draft'::text) AND (issuance IS NULL) AND (sent_on IS NULL) AND (valid_until IS NULL) AND (resolved_on IS NULL)) OR ((status = ANY (ARRAY['sent'::text, 'accepted'::text, 'rejected'::text, 'expired'::text])) AND (issuance IS NOT NULL) AND (sent_on IS NOT NULL) AND (valid_until IS NOT NULL) AND (valid_until > sent_on) AND
CASE status
    WHEN 'sent'::text THEN (resolved_on IS NULL)
    WHEN 'expired'::text THEN ((resolved_on IS NOT NULL) AND (resolved_on > valid_until))
    ELSE ((resolved_on IS NOT NULL) AND ((resolved_on >= sent_on) AND (resolved_on <= valid_until)))
END))),
    CONSTRAINT proposals_currency_check CHECK ((currency = 'BRL'::bpchar)),
    CONSTRAINT proposals_version_check CHECK ((version > 0))
);


--
-- Name: proposals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.proposals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: proposals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.proposals_id_seq OWNED BY public.proposals.id;


--
-- Name: publication_deadlines; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.publication_deadlines (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    publication_id bigint NOT NULL,
    deadline_id bigint NOT NULL,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: publication_deadlines_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.publication_deadlines_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: publication_deadlines_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.publication_deadlines_id_seq OWNED BY public.publication_deadlines.id;


--
-- Name: publication_import_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.publication_import_runs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    source character varying(20) NOT NULL,
    query_kind character varying(20) NOT NULL,
    query_key character varying(40) NOT NULL,
    date_from date NOT NULL,
    date_to date NOT NULL,
    started_at timestamp(6) without time zone NOT NULL,
    finished_at timestamp(6) without time zone,
    http_status integer,
    requests integer DEFAULT 0 NOT NULL,
    items_seen integer DEFAULT 0 NOT NULL,
    items_kept integer DEFAULT 0 NOT NULL,
    items_new integer DEFAULT 0 NOT NULL,
    items_changed integer DEFAULT 0 NOT NULL,
    items_cancelled integer DEFAULT 0 NOT NULL,
    error character varying(255),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: publication_import_runs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.publication_import_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: publication_import_runs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.publication_import_runs_id_seq OWNED BY public.publication_import_runs.id;


--
-- Name: publication_reviews; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.publication_reviews (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    publication_id bigint NOT NULL,
    deadline_id bigint NOT NULL,
    kind character varying(20) NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    previous_sha256 character varying(64) NOT NULL,
    current_sha256 character varying(64) NOT NULL,
    fatal_deadline_before date NOT NULL,
    fatal_deadline_after date,
    trigger_date_after date,
    decision_reason text,
    decided_by_id bigint,
    decided_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: publication_reviews_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.publication_reviews_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: publication_reviews_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.publication_reviews_id_seq OWNED BY public.publication_reviews.id;


--
-- Name: publication_revisions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.publication_revisions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    publication_id bigint NOT NULL,
    raw_payload jsonb NOT NULL,
    content_sha256 character varying(64) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    sealed_payload text
);


--
-- Name: publication_revisions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.publication_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: publication_revisions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.publication_revisions_id_seq OWNED BY public.publication_revisions.id;


--
-- Name: publications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.publications (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    source character varying(20) NOT NULL,
    source_id character varying(64) NOT NULL,
    source_hash character varying(255),
    source_url text,
    tribunal character varying(20) NOT NULL,
    court_unit character varying(500),
    court_unit_source_id character varying(64),
    case_number character varying(25),
    communication_type character varying(255),
    document_type character varying(255),
    procedural_class character varying(255),
    medium character varying(2),
    availability_date date NOT NULL,
    publication_date date,
    publication_rule_version character varying(32),
    raw_text text NOT NULL,
    raw_payload jsonb NOT NULL,
    content_sha256 character varying(64) NOT NULL,
    source_active boolean DEFAULT true NOT NULL,
    cancelled_on date,
    cancellation_reason text,
    legal_case_id bigint,
    match_reason character varying(20),
    matched_by_user_id bigint,
    suggested_user_id bigint,
    status character varying(20) NOT NULL,
    dismissed_reason text,
    seen_at timestamp(6) without time zone,
    first_seen_at timestamp(6) without time zone NOT NULL,
    last_seen_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    sealed_content text,
    content_purged_at timestamp(6) without time zone,
    portal_visible boolean DEFAULT false NOT NULL,
    portal_summary_encrypted text,
    portal_summary_draft_encrypted text,
    portal_summary_approved_by_id bigint,
    portal_summary_approved_at timestamp with time zone
);


--
-- Name: publications_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.publications_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: publications_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.publications_id_seq OWNED BY public.publications.id;


--
-- Name: rag_chunks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rag_chunks (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    source_type text NOT NULL,
    source_id bigint NOT NULL,
    chunk_index integer NOT NULL,
    legal_case_id bigint,
    embedding_model text NOT NULL,
    embedding_dimensions integer NOT NULL,
    content_hash character(64) NOT NULL,
    content_encrypted text NOT NULL,
    embedding public.vector(1536) NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT rag_chunks_chunk_index_check CHECK ((chunk_index >= 0)),
    CONSTRAINT rag_chunks_content_hash_check CHECK ((content_hash ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT rag_chunks_embedding_dimensions_check CHECK (((embedding_dimensions >= 1) AND (embedding_dimensions <= 2000))),
    CONSTRAINT rag_chunks_source_type_check CHECK ((source_type = ANY (ARRAY['vault_document'::text, 'legal_case'::text, 'publication'::text, 'firm_memory'::text])))
);


--
-- Name: rag_chunks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.rag_chunks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: rag_chunks_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.rag_chunks_id_seq OWNED BY public.rag_chunks.id;


--
-- Name: rate_bands; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rate_bands (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    code character varying(48) NOT NULL,
    name character varying(100) NOT NULL
);


--
-- Name: rate_bands_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.rate_bands_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: rate_bands_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.rate_bands_id_seq OWNED BY public.rate_bands.id;


--
-- Name: sealed_case_views; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sealed_case_views (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    user_id bigint,
    surface character varying(40) NOT NULL,
    viewed_at timestamp(6) without time zone NOT NULL,
    user_pseudonym character varying(80),
    CONSTRAINT sealed_case_views_viewer_present CHECK (((user_id IS NOT NULL) OR (user_pseudonym IS NOT NULL)))
);


--
-- Name: sealed_case_views_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.sealed_case_views_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: sealed_case_views_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.sealed_case_views_id_seq OWNED BY public.sealed_case_views.id;


--
-- Name: seccional_fee_minimums; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.seccional_fee_minimums (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    uf character varying(2) NOT NULL,
    service character varying(120) NOT NULL,
    practice_area text,
    minimum_cents bigint NOT NULL,
    currency character(3) DEFAULT 'BRL'::bpchar NOT NULL,
    CONSTRAINT seccional_fee_minimums_currency_check CHECK ((currency = 'BRL'::bpchar)),
    CONSTRAINT seccional_fee_minimums_minimum_cents_check CHECK (((minimum_cents >= 1) AND (minimum_cents <= '1000000000000'::bigint)))
);


--
-- Name: seccional_fee_minimums_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.seccional_fee_minimums_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: seccional_fee_minimums_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.seccional_fee_minimums_id_seq OWNED BY public.seccional_fee_minimums.id;


--
-- Name: security_incident_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.security_incident_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    incident_id bigint NOT NULL,
    actor_user_id bigint,
    actor_pseudonym character varying(120),
    event_type character varying(64) NOT NULL,
    summary_encrypted text,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: security_incident_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.security_incident_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: security_incident_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.security_incident_events_id_seq OWNED BY public.security_incident_events.id;


--
-- Name: security_incidents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.security_incidents (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    reported_by_user_id bigint,
    title character varying(255) NOT NULL,
    incident_type character varying(64) NOT NULL,
    detected_at timestamp with time zone NOT NULL,
    systems_affected text NOT NULL,
    data_categories_affected text NOT NULL,
    estimated_subjects_count integer,
    severity character varying(20) NOT NULL,
    relevant_risk boolean DEFAULT false NOT NULL,
    containment_measures_encrypted text NOT NULL,
    status character varying(30) DEFAULT 'aberto'::character varying NOT NULL,
    anpd_notified_at timestamp with time zone,
    subjects_notified_at timestamp with time zone,
    anpd_deadline_at timestamp with time zone,
    checklist_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT security_incidents_severity_check CHECK (((severity)::text = ANY ((ARRAY['baixo'::character varying, 'medio'::character varying, 'alto'::character varying, 'critico'::character varying])::text[]))),
    CONSTRAINT security_incidents_status_check CHECK (((status)::text = ANY ((ARRAY['aberto'::character varying, 'em_contencao'::character varying, 'comunicado_anpd'::character varying, 'encerrado'::character varying])::text[]))),
    CONSTRAINT security_incidents_type_check CHECK (((incident_type)::text = ANY ((ARRAY['vazamento'::character varying, 'acesso_indevido'::character varying, 'indisponibilidade'::character varying, 'perda_dispositivo'::character varying, 'outro'::character varying])::text[])))
);


--
-- Name: security_incidents_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.security_incidents_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: security_incidents_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.security_incidents_id_seq OWNED BY public.security_incidents.id;


--
-- Name: sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sessions (
    id character varying(255) NOT NULL,
    user_id bigint,
    ip_address character varying(45),
    user_agent text,
    payload text NOT NULL,
    last_activity timestamp(6) without time zone NOT NULL
);


--
-- Name: signature_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.signature_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    request_id bigint NOT NULL,
    action character varying(40) NOT NULL,
    from_status character varying(16),
    to_status character varying(16),
    actor_user_id bigint,
    actor_pseudonym character varying(64),
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: signature_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.signature_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: signature_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.signature_events_id_seq OWNED BY public.signature_events.id;


--
-- Name: signature_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.signature_requests (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    vault_document_id bigint,
    vault_version_number integer NOT NULL,
    pre_sign_sha256 character varying(64) NOT NULL,
    status character varying(16) DEFAULT 'pending'::character varying NOT NULL,
    provider character varying(20),
    provider_ref character varying(160),
    callback_token_sha256 character varying(64),
    signed_sha256 character varying(64),
    signed_version_id bigint,
    created_by_user_id bigint,
    sent_by_user_id bigint,
    cancelled_by_user_id bigint,
    sent_at timestamp with time zone,
    signed_at timestamp with time zone,
    cancelled_at timestamp with time zone,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    closed_at timestamp with time zone,
    CONSTRAINT signature_requests_sha256_check CHECK ((char_length((pre_sign_sha256)::text) = 64)),
    CONSTRAINT signature_requests_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'sending'::character varying, 'sent'::character varying, 'signed'::character varying, 'refused'::character varying, 'cancelled'::character varying, 'failed'::character varying])::text[])))
);


--
-- Name: signature_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.signature_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: signature_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.signature_requests_id_seq OWNED BY public.signature_requests.id;


--
-- Name: signature_signers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.signature_signers (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    request_id bigint NOT NULL,
    "position" integer NOT NULL,
    name_encrypted text NOT NULL,
    email_encrypted text NOT NULL,
    contact_id bigint,
    status character varying(16) DEFAULT 'pending'::character varying NOT NULL,
    signed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    pii_scrubbed_at timestamp with time zone,
    CONSTRAINT signature_signers_position_check CHECK ((("position" >= 1) AND ("position" <= 10))),
    CONSTRAINT signature_signers_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'signed'::character varying, 'refused'::character varying])::text[])))
);


--
-- Name: signature_signers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.signature_signers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: signature_signers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.signature_signers_id_seq OWNED BY public.signature_signers.id;


--
-- Name: sod_overrides; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sod_overrides (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    rule_key character varying(64) NOT NULL,
    justification text NOT NULL,
    relaxed_by_user_id bigint NOT NULL,
    relaxed_at timestamp with time zone DEFAULT now() NOT NULL,
    revoked_at timestamp with time zone,
    revoked_by_user_id bigint
);


--
-- Name: sod_overrides_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.sod_overrides_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: sod_overrides_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.sod_overrides_id_seq OWNED BY public.sod_overrides.id;


--
-- Name: stagnation_alerts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.stagnation_alerts (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    responsible_user_id bigint,
    last_movement_on date NOT NULL,
    days_without_movement integer NOT NULL,
    threshold_days integer NOT NULL,
    status character varying(20) DEFAULT 'open'::character varying NOT NULL,
    dismissed_by_id bigint,
    dismissed_reason text,
    dismissed_until date,
    dismissed_at timestamp(6) without time zone,
    resolved_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    kind character varying(30) DEFAULT 'threshold'::character varying NOT NULL,
    stage character varying(20),
    legal_date date
);


--
-- Name: stagnation_alerts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.stagnation_alerts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: stagnation_alerts_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.stagnation_alerts_id_seq OWNED BY public.stagnation_alerts.id;


--
-- Name: stagnation_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.stagnation_rules (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    practice_area character varying(100),
    days integer NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: stagnation_rules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.stagnation_rules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: stagnation_rules_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.stagnation_rules_id_seq OWNED BY public.stagnation_rules.id;


--
-- Name: sucumbencia_split_agreements; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sucumbencia_split_agreements (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    member_id bigint NOT NULL,
    firm_bps integer NOT NULL,
    lawyer_bps integer NOT NULL,
    signed_reference_encrypted text NOT NULL,
    valid_from date NOT NULL,
    valid_until date,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT sucumbencia_split_agreements_check CHECK (((firm_bps + lawyer_bps) = 10000)),
    CONSTRAINT sucumbencia_split_agreements_check1 CHECK (((valid_until IS NULL) OR (valid_until >= valid_from))),
    CONSTRAINT sucumbencia_split_agreements_firm_bps_check CHECK (((firm_bps >= 0) AND (firm_bps <= 10000))),
    CONSTRAINT sucumbencia_split_agreements_firm_bps_check1 CHECK (((firm_bps >= 1) AND (firm_bps <= 9999))),
    CONSTRAINT sucumbencia_split_agreements_lawyer_bps_check CHECK (((lawyer_bps >= 0) AND (lawyer_bps <= 10000))),
    CONSTRAINT sucumbencia_split_agreements_lawyer_bps_check1 CHECK (((lawyer_bps >= 1) AND (lawyer_bps <= 9999)))
);


--
-- Name: sucumbencia_split_agreements_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.sucumbencia_split_agreements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: sucumbencia_split_agreements_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.sucumbencia_split_agreements_id_seq OWNED BY public.sucumbencia_split_agreements.id;


--
-- Name: tasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.tasks (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    legal_case_id bigint,
    assignee_id bigint,
    area character varying(255) NOT NULL,
    title character varying(255) NOT NULL,
    description text,
    status character varying(255) NOT NULL,
    due_on date,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    priority character varying(255) DEFAULT 'normal'::character varying NOT NULL,
    completed_at timestamp(6) without time zone,
    created_by_id bigint,
    collection_title_id bigint
);


--
-- Name: tasks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.tasks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: tasks_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.tasks_id_seq OWNED BY public.tasks.id;


--
-- Name: tax_period_confirmations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.tax_period_confirmations (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    period_month date NOT NULL,
    sequence integer NOT NULL,
    regime character varying(24) NOT NULL,
    basis character varying(12) NOT NULL,
    rule_version character varying(32) NOT NULL,
    profile_revision bigint NOT NULL,
    gross_revenue_cents bigint NOT NULL,
    estimated_cents bigint NOT NULL,
    credits_cents bigint NOT NULL,
    net_due_cents bigint NOT NULL,
    computed jsonb NOT NULL,
    computed_sha256 character varying(64) NOT NULL,
    confirmed_by_user_id bigint,
    confirmed_by_pseudonym character varying(64),
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT tax_confirmations_amounts_check CHECK (((gross_revenue_cents >= 0) AND (estimated_cents >= 0) AND (credits_cents >= 0) AND (net_due_cents >= 0))),
    CONSTRAINT tax_confirmations_basis_check CHECK (((basis)::text = ANY ((ARRAY['caixa'::character varying, 'competencia'::character varying])::text[]))),
    CONSTRAINT tax_confirmations_month_check CHECK ((EXTRACT(day FROM period_month) = (1)::numeric)),
    CONSTRAINT tax_confirmations_regime_check CHECK (((regime)::text = ANY ((ARRAY['simples_nacional'::character varying, 'lucro_presumido'::character varying, 'lucro_real_manual'::character varying])::text[]))),
    CONSTRAINT tax_confirmations_sequence_check CHECK ((sequence >= 1))
);


--
-- Name: tax_period_confirmations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.tax_period_confirmations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: tax_period_confirmations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.tax_period_confirmations_id_seq OWNED BY public.tax_period_confirmations.id;


--
-- Name: time_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.time_entries (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    membership_id bigint NOT NULL,
    legal_case_id bigint NOT NULL,
    worked_on date NOT NULL,
    minutes integer NOT NULL,
    description text NOT NULL,
    billable boolean DEFAULT true NOT NULL,
    status text DEFAULT 'rascunho'::text NOT NULL,
    rate_cents_snapshot bigint,
    band_code_snapshot text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    invoice_id bigint,
    CONSTRAINT time_entries_check CHECK ((((status = ANY (ARRAY['aprovado'::text, 'faturado'::text])) AND (rate_cents_snapshot IS NOT NULL) AND (band_code_snapshot IS NOT NULL)) OR ((status <> ALL (ARRAY['aprovado'::text, 'faturado'::text])) AND (rate_cents_snapshot IS NULL) AND (band_code_snapshot IS NULL)))),
    CONSTRAINT time_entries_minutes_check CHECK (((minutes >= 1) AND (minutes <= 1440))),
    CONSTRAINT time_entries_rate_cents_snapshot_check CHECK (((rate_cents_snapshot IS NULL) OR ((rate_cents_snapshot >= 0) AND (rate_cents_snapshot <= '1000000000000'::bigint)))),
    CONSTRAINT time_entries_status_check CHECK ((status = ANY (ARRAY['rascunho'::text, 'enviado'::text, 'aprovado'::text, 'faturado'::text])))
);


--
-- Name: time_entries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.time_entries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: time_entries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.time_entries_id_seq OWNED BY public.time_entries.id;


--
-- Name: user_two_factor; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_two_factor (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    totp_secret_encrypted text NOT NULL,
    recovery_codes_hashes_encrypted text NOT NULL,
    enabled_at timestamp with time zone,
    failed_attempts integer DEFAULT 0 NOT NULL,
    locked_until timestamp with time zone,
    last_used_step bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: user_two_factor_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.user_two_factor_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: user_two_factor_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.user_two_factor_id_seq OWNED BY public.user_two_factor.id;


--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255) NOT NULL,
    email_verified_at timestamp(6) without time zone,
    password character varying(255) NOT NULL,
    remember_token character varying(100),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    deleted_at timestamp(6) without time zone
);


--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;


--
-- Name: vault_access_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_access_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    document_id bigint NOT NULL,
    user_id bigint NOT NULL,
    action text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT vault_access_logs_action_check CHECK ((action = ANY (ARRAY['view'::text, 'download'::text, 'upload'::text, 'delete'::text])))
);


--
-- Name: vault_access_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_access_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_access_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_access_logs_id_seq OWNED BY public.vault_access_logs.id;


--
-- Name: vault_disposal_request_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_disposal_request_items (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    disposal_request_id bigint NOT NULL,
    document_id bigint NOT NULL,
    sha256 character(64) NOT NULL
);


--
-- Name: vault_disposal_request_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_disposal_request_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_disposal_request_items_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_disposal_request_items_id_seq OWNED BY public.vault_disposal_request_items.id;


--
-- Name: vault_disposal_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_disposal_requests (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    requested_by_id bigint,
    requested_by_pseudonym character varying(120),
    reason_encrypted text NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    decided_by_id bigint,
    decided_by_pseudonym character varying(120),
    decided_at timestamp with time zone,
    decision_note_encrypted text,
    revision bigint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT vault_disposal_requests_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'approved'::character varying, 'rejected'::character varying])::text[])))
);


--
-- Name: vault_disposal_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_disposal_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_disposal_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_disposal_requests_id_seq OWNED BY public.vault_disposal_requests.id;


--
-- Name: vault_disposal_terms; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_disposal_terms (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    disposal_request_id bigint NOT NULL,
    requested_by_id bigint,
    requested_by_pseudonym character varying(120),
    approved_by_id bigint,
    approved_by_pseudonym character varying(120),
    reason_encrypted text NOT NULL,
    items_json jsonb NOT NULL,
    disposed_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: vault_disposal_terms_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_disposal_terms_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_disposal_terms_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_disposal_terms_id_seq OWNED BY public.vault_disposal_terms.id;


--
-- Name: vault_document_lifecycle_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_document_lifecycle_logs (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    document_id bigint NOT NULL,
    user_id bigint,
    user_pseudonym character varying(120),
    from_state character varying(24),
    to_state character varying(24) NOT NULL,
    reason_encrypted text,
    outside_platform_signed boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: vault_document_lifecycle_logs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_document_lifecycle_logs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_document_lifecycle_logs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_document_lifecycle_logs_id_seq OWNED BY public.vault_document_lifecycle_logs.id;


--
-- Name: vault_document_versions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_document_versions (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    document_id bigint NOT NULL,
    version_number integer NOT NULL,
    disk text NOT NULL,
    storage_path text NOT NULL,
    data_key_encrypted text NOT NULL,
    mime_type text NOT NULL,
    size_bytes bigint NOT NULL,
    sha256 character(64) NOT NULL,
    uploaded_by_id bigint,
    change_note_encrypted text,
    restored_from_version_id bigint,
    erased_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT vault_document_versions_sha256_check CHECK ((sha256 ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT vault_document_versions_size_bytes_check CHECK ((size_bytes >= 1)),
    CONSTRAINT vault_document_versions_version_number_check CHECK ((version_number >= 1))
);


--
-- Name: vault_document_versions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_document_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_document_versions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_document_versions_id_seq OWNED BY public.vault_document_versions.id;


--
-- Name: vault_documents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_documents (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    title_encrypted text NOT NULL,
    kind text NOT NULL,
    legal_case_id bigint,
    contact_id bigint,
    uploaded_by_id bigint,
    retention_obligation boolean DEFAULT false NOT NULL,
    erased_at timestamp with time zone,
    disk text NOT NULL,
    storage_path text NOT NULL,
    data_key_encrypted text NOT NULL,
    mime_type text NOT NULL,
    size_bytes bigint NOT NULL,
    sha256 character(64) NOT NULL,
    source_filing_proof_id bigint,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    external_connector text,
    external_drive_id text,
    external_item_id text,
    external_etag text,
    transcript_encrypted text,
    transcript_model character varying(100),
    transcribed_at timestamp with time zone,
    confidentiality_level character varying(20) DEFAULT 'normal'::character varying NOT NULL,
    lifecycle_state character varying(24) DEFAULT 'arquivado'::character varying NOT NULL,
    requires_review boolean DEFAULT false NOT NULL,
    draft_author_id bigint,
    current_version_number integer DEFAULT 1 NOT NULL,
    revision bigint DEFAULT 1 NOT NULL,
    document_origin character varying(20) DEFAULT 'nato_digital'::character varying NOT NULL,
    digitized_at date,
    digitized_by_name_encrypted text,
    digitization_document_type character varying(120),
    digitization_process_encrypted text,
    last_integrity_check_at timestamp with time zone,
    last_integrity_status character varying(20),
    archived_at timestamp with time zone,
    retention_ends_on date,
    legal_hold boolean DEFAULT false NOT NULL,
    legal_hold_reason_encrypted text,
    legal_hold_by_id bigint,
    legal_hold_at timestamp with time zone,
    CONSTRAINT vault_documents_confidentiality_level_check CHECK (((confidentiality_level)::text = ANY ((ARRAY['normal'::character varying, 'confidencial'::character varying, 'sigiloso'::character varying])::text[]))),
    CONSTRAINT vault_documents_integrity_status_check CHECK (((last_integrity_status IS NULL) OR ((last_integrity_status)::text = ANY ((ARRAY['ok'::character varying, 'corrupted'::character varying])::text[])))),
    CONSTRAINT vault_documents_kind_check CHECK ((kind = ANY (ARRAY['contract'::text, 'petition'::text, 'power_of_attorney'::text, 'evidence'::text, 'receipt'::text, 'other'::text]))),
    CONSTRAINT vault_documents_lifecycle_state_check CHECK (((lifecycle_state)::text = ANY ((ARRAY['solicitado'::character varying, 'rascunho'::character varying, 'em_revisao'::character varying, 'aprovado'::character varying, 'em_assinatura'::character varying, 'assinado'::character varying, 'arquivado'::character varying, 'retencao'::character varying, 'descartado'::character varying])::text[]))),
    CONSTRAINT vault_documents_mime_type_check CHECK ((mime_type = ANY (ARRAY['application/pdf'::text, 'application/zip'::text, 'text/plain'::text, 'image/jpeg'::text, 'image/png'::text, 'image/webp'::text, 'image/heic'::text, 'image/heif'::text, 'audio/mpeg'::text, 'audio/mp3'::text, 'audio/wav'::text, 'audio/m4a'::text, 'audio/ogg'::text, 'audio/webm'::text, 'video/mp4'::text, 'video/webm'::text]))),
    CONSTRAINT vault_documents_origin_check CHECK (((document_origin)::text = ANY ((ARRAY['nato_digital'::character varying, 'digitalizado'::character varying])::text[]))),
    CONSTRAINT vault_documents_sha256_check CHECK ((sha256 ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT vault_documents_size_bytes_check CHECK (((size_bytes >= 1) AND (size_bytes <= 10485760)))
);


--
-- Name: vault_documents_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_documents_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_documents_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_documents_id_seq OWNED BY public.vault_documents.id;


--
-- Name: vault_retention_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vault_retention_policies (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    document_kind text NOT NULL,
    retention_years integer NOT NULL,
    legal_floor_years integer NOT NULL,
    updated_by_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT vault_retention_policies_check CHECK ((retention_years >= legal_floor_years)),
    CONSTRAINT vault_retention_policies_document_kind_check CHECK ((document_kind = ANY (ARRAY['contract'::text, 'petition'::text, 'power_of_attorney'::text, 'evidence'::text, 'receipt'::text, 'other'::text]))),
    CONSTRAINT vault_retention_policies_legal_floor_years_check CHECK ((legal_floor_years >= 1))
);


--
-- Name: vault_retention_policies_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.vault_retention_policies_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: vault_retention_policies_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.vault_retention_policies_id_seq OWNED BY public.vault_retention_policies.id;


--
-- Name: whatsapp_connections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.whatsapp_connections (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    waba_id character varying(64) NOT NULL,
    phone_number_id character varying(64) NOT NULL,
    display_phone_number character varying(32),
    access_token_encrypted text NOT NULL,
    verify_token_encrypted text NOT NULL,
    status character varying(32) DEFAULT 'connected'::character varying NOT NULL,
    revision bigint DEFAULT 1 NOT NULL,
    configured_by_user_id bigint,
    configured_at timestamp(6) without time zone,
    last_webhook_at timestamp(6) without time zone,
    last_error_code character varying(64),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT whatsapp_connections_status_check CHECK (((status)::text = ANY ((ARRAY['connected'::character varying, 'disconnected'::character varying, 'error'::character varying])::text[])))
);


--
-- Name: whatsapp_connections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.whatsapp_connections_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: whatsapp_connections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.whatsapp_connections_id_seq OWNED BY public.whatsapp_connections.id;


--
-- Name: whatsapp_hourly_turn_caps; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.whatsapp_hourly_turn_caps (
    firm_id bigint NOT NULL,
    phone_hash character varying(64) NOT NULL,
    bucket_start timestamp(6) without time zone NOT NULL,
    turn_count integer DEFAULT 0 NOT NULL
);


--
-- Name: whatsapp_messages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.whatsapp_messages (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    thread_id bigint NOT NULL,
    contact_id bigint,
    wamid character varying(128),
    direction character varying(16) NOT NULL,
    message_type character varying(32) DEFAULT 'text'::character varying NOT NULL,
    sender_kind character varying(16) NOT NULL,
    sender_user_id bigint,
    body_encrypted text NOT NULL,
    template_name character varying(128),
    window_expires_at timestamp(6) without time zone,
    event_timestamp timestamp(6) without time zone NOT NULL,
    delivery_status character varying(32) DEFAULT 'received'::character varying NOT NULL,
    error_code character varying(64),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT whatsapp_messages_direction_check CHECK (((direction)::text = ANY ((ARRAY['inbound'::character varying, 'outbound'::character varying])::text[]))),
    CONSTRAINT whatsapp_messages_message_type_check CHECK (((message_type)::text = ANY ((ARRAY['text'::character varying, 'template'::character varying, 'fallback'::character varying, 'media'::character varying])::text[]))),
    CONSTRAINT whatsapp_messages_sender_kind_check CHECK (((sender_kind)::text = ANY ((ARRAY['contact'::character varying, 'assistant'::character varying, 'staff'::character varying, 'system'::character varying])::text[])))
);


--
-- Name: whatsapp_messages_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.whatsapp_messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: whatsapp_messages_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.whatsapp_messages_id_seq OWNED BY public.whatsapp_messages.id;


--
-- Name: whatsapp_threads; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.whatsapp_threads (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    contact_id bigint,
    phone_hash character varying(64) NOT NULL,
    phone_encrypted text NOT NULL,
    contact_name_encrypted text,
    opted_in_at timestamp(6) without time zone,
    opted_out_at timestamp(6) without time zone,
    window_expires_at timestamp(6) without time zone,
    last_inbound_at timestamp(6) without time zone,
    last_message_at timestamp(6) without time zone,
    needs_human_attention boolean DEFAULT false NOT NULL,
    ai_intake_state_encrypted text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);


--
-- Name: whatsapp_threads_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.whatsapp_threads_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: whatsapp_threads_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.whatsapp_threads_id_seq OWNED BY public.whatsapp_threads.id;


--
-- Name: whatsapp_webhook_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.whatsapp_webhook_events (
    id bigint NOT NULL,
    firm_id bigint NOT NULL,
    wamid character varying(128) NOT NULL,
    phone_number_id character varying(64) NOT NULL,
    phone_hash character varying(64),
    payload_encrypted text NOT NULL,
    event_timestamp timestamp(6) without time zone NOT NULL,
    status character varying(32) DEFAULT 'queued'::character varying NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    last_error character varying(255),
    processed_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT whatsapp_webhook_events_status_check CHECK (((status)::text = ANY ((ARRAY['queued'::character varying, 'processing'::character varying, 'processed'::character varying, 'failed'::character varying])::text[])))
);


--
-- Name: whatsapp_webhook_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.whatsapp_webhook_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: whatsapp_webhook_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.whatsapp_webhook_events_id_seq OWNED BY public.whatsapp_webhook_events.id;


--
-- Name: access_reviews id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_reviews ALTER COLUMN id SET DEFAULT nextval('public.access_reviews_id_seq'::regclass);


--
-- Name: activity_log id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.activity_log ALTER COLUMN id SET DEFAULT nextval('public.activity_log_id_seq'::regclass);


--
-- Name: agent_messages id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages ALTER COLUMN id SET DEFAULT nextval('public.agent_messages_id_seq'::regclass);


--
-- Name: agent_plan_revisions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_plan_revisions ALTER COLUMN id SET DEFAULT nextval('public.agent_plan_revisions_id_seq'::regclass);


--
-- Name: agent_proposals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals ALTER COLUMN id SET DEFAULT nextval('public.agent_proposals_id_seq'::regclass);


--
-- Name: agent_run_attachments id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments ALTER COLUMN id SET DEFAULT nextval('public.agent_run_attachments_id_seq'::regclass);


--
-- Name: agent_runs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs ALTER COLUMN id SET DEFAULT nextval('public.agent_runs_id_seq'::regclass);


--
-- Name: agent_sessions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions ALTER COLUMN id SET DEFAULT nextval('public.agent_sessions_id_seq'::regclass);


--
-- Name: agent_subtasks id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_subtasks ALTER COLUMN id SET DEFAULT nextval('public.agent_subtasks_id_seq'::regclass);


--
-- Name: agent_tool_calls id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls ALTER COLUMN id SET DEFAULT nextval('public.agent_tool_calls_id_seq'::regclass);


--
-- Name: ai_usage_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ai_usage_events ALTER COLUMN id SET DEFAULT nextval('public.ai_usage_events_id_seq'::regclass);


--
-- Name: appointments id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments ALTER COLUMN id SET DEFAULT nextval('public.appointments_id_seq'::regclass);


--
-- Name: bank_reconciliation_matches id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches ALTER COLUMN id SET DEFAULT nextval('public.bank_reconciliation_matches_id_seq'::regclass);


--
-- Name: bank_statement_imports id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports ALTER COLUMN id SET DEFAULT nextval('public.bank_statement_imports_id_seq'::regclass);


--
-- Name: bank_statement_lines id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines ALTER COLUMN id SET DEFAULT nextval('public.bank_statement_lines_id_seq'::regclass);


--
-- Name: break_glass_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests ALTER COLUMN id SET DEFAULT nextval('public.break_glass_requests_id_seq'::regclass);


--
-- Name: caderno_runs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.caderno_runs ALTER COLUMN id SET DEFAULT nextval('public.caderno_runs_id_seq'::regclass);


--
-- Name: calendar_entries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries ALTER COLUMN id SET DEFAULT nextval('public.calendar_entries_id_seq'::regclass);


--
-- Name: case_billing_configs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_billing_configs ALTER COLUMN id SET DEFAULT nextval('public.case_billing_configs_id_seq'::regclass);


--
-- Name: case_expense_opponent_reimbursements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements ALTER COLUMN id SET DEFAULT nextval('public.case_expense_opponent_reimbursements_id_seq'::regclass);


--
-- Name: case_expense_receipt_deletion_outbox id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipt_deletion_outbox ALTER COLUMN id SET DEFAULT nextval('public.case_expense_receipt_deletion_outbox_id_seq'::regclass);


--
-- Name: case_expense_receipts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipts ALTER COLUMN id SET DEFAULT nextval('public.case_expense_receipts_id_seq'::regclass);


--
-- Name: case_expenses id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses ALTER COLUMN id SET DEFAULT nextval('public.case_expenses_id_seq'::regclass);


--
-- Name: case_fee_agreements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements ALTER COLUMN id SET DEFAULT nextval('public.case_fee_agreements_id_seq'::regclass);


--
-- Name: case_fee_destaque_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests ALTER COLUMN id SET DEFAULT nextval('public.case_fee_destaque_requests_id_seq'::regclass);


--
-- Name: case_fee_distributions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions ALTER COLUMN id SET DEFAULT nextval('public.case_fee_distributions_id_seq'::regclass);


--
-- Name: case_fee_event_titles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles ALTER COLUMN id SET DEFAULT nextval('public.case_fee_event_titles_id_seq'::regclass);


--
-- Name: case_fee_event_transitions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_transitions ALTER COLUMN id SET DEFAULT nextval('public.case_fee_event_transitions_id_seq'::regclass);


--
-- Name: case_fee_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events ALTER COLUMN id SET DEFAULT nextval('public.case_fee_events_id_seq'::regclass);


--
-- Name: case_fee_reciprocal_obligations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations ALTER COLUMN id SET DEFAULT nextval('public.case_fee_reciprocal_obligations_id_seq'::regclass);


--
-- Name: case_members id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members ALTER COLUMN id SET DEFAULT nextval('public.case_members_id_seq'::regclass);


--
-- Name: channel_capture_entries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries ALTER COLUMN id SET DEFAULT nextval('public.channel_capture_entries_id_seq'::regclass);


--
-- Name: client_fund_receipt_reversals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals ALTER COLUMN id SET DEFAULT nextval('public.client_fund_receipt_reversals_id_seq'::regclass);


--
-- Name: client_fund_receipts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts ALTER COLUMN id SET DEFAULT nextval('public.client_fund_receipts_id_seq'::regclass);


--
-- Name: client_fund_statement_items id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items ALTER COLUMN id SET DEFAULT nextval('public.client_fund_statement_items_id_seq'::regclass);


--
-- Name: client_fund_statement_reversals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals ALTER COLUMN id SET DEFAULT nextval('public.client_fund_statement_reversals_id_seq'::regclass);


--
-- Name: client_fund_statements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements ALTER COLUMN id SET DEFAULT nextval('public.client_fund_statements_id_seq'::regclass);


--
-- Name: collection_outbox id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox ALTER COLUMN id SET DEFAULT nextval('public.collection_outbox_id_seq'::regclass);


--
-- Name: collection_reminders id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reminders ALTER COLUMN id SET DEFAULT nextval('public.collection_reminders_id_seq'::regclass);


--
-- Name: confidential_access_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confidential_access_logs ALTER COLUMN id SET DEFAULT nextval('public.confidential_access_logs_id_seq'::regclass);


--
-- Name: connector_audit_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_audit_logs ALTER COLUMN id SET DEFAULT nextval('public.connector_audit_logs_id_seq'::regclass);


--
-- Name: connector_connections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_connections ALTER COLUMN id SET DEFAULT nextval('public.connector_connections_id_seq'::regclass);


--
-- Name: connector_oauth_states id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_oauth_states ALTER COLUMN id SET DEFAULT nextval('public.connector_oauth_states_id_seq'::regclass);


--
-- Name: contacts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contacts ALTER COLUMN id SET DEFAULT nextval('public.contacts_id_seq'::regclass);


--
-- Name: court_calendar_years id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_calendar_years ALTER COLUMN id SET DEFAULT nextval('public.court_calendar_years_id_seq'::regclass);


--
-- Name: court_credentials id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials ALTER COLUMN id SET DEFAULT nextval('public.court_credentials_id_seq'::regclass);


--
-- Name: court_units id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_units ALTER COLUMN id SET DEFAULT nextval('public.court_units_id_seq'::regclass);


--
-- Name: courts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.courts ALTER COLUMN id SET DEFAULT nextval('public.courts_id_seq'::regclass);


--
-- Name: data_subject_request_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_request_events ALTER COLUMN id SET DEFAULT nextval('public.data_subject_request_events_id_seq'::regclass);


--
-- Name: data_subject_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests ALTER COLUMN id SET DEFAULT nextval('public.data_subject_requests_id_seq'::regclass);


--
-- Name: deadline_reviews id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews ALTER COLUMN id SET DEFAULT nextval('public.deadline_reviews_id_seq'::regclass);


--
-- Name: deadlines id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines ALTER COLUMN id SET DEFAULT nextval('public.deadlines_id_seq'::regclass);


--
-- Name: djen_tribunals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.djen_tribunals ALTER COLUMN id SET DEFAULT nextval('public.djen_tribunals_id_seq'::regclass);


--
-- Name: document_clause_versions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clause_versions ALTER COLUMN id SET DEFAULT nextval('public.document_clause_versions_id_seq'::regclass);


--
-- Name: document_clauses id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clauses ALTER COLUMN id SET DEFAULT nextval('public.document_clauses_id_seq'::regclass);


--
-- Name: document_generations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_generations ALTER COLUMN id SET DEFAULT nextval('public.document_generations_id_seq'::regclass);


--
-- Name: document_obligation_alerts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_alerts ALTER COLUMN id SET DEFAULT nextval('public.document_obligation_alerts_id_seq'::regclass);


--
-- Name: document_obligation_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_events ALTER COLUMN id SET DEFAULT nextval('public.document_obligation_events_id_seq'::regclass);


--
-- Name: document_obligations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations ALTER COLUMN id SET DEFAULT nextval('public.document_obligations_id_seq'::regclass);


--
-- Name: document_requirements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements ALTER COLUMN id SET DEFAULT nextval('public.document_requirements_id_seq'::regclass);


--
-- Name: document_template_publications id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_publications ALTER COLUMN id SET DEFAULT nextval('public.document_template_publications_id_seq'::regclass);


--
-- Name: document_template_versions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_versions ALTER COLUMN id SET DEFAULT nextval('public.document_template_versions_id_seq'::regclass);


--
-- Name: document_templates id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_templates ALTER COLUMN id SET DEFAULT nextval('public.document_templates_id_seq'::regclass);


--
-- Name: document_validation_results id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results ALTER COLUMN id SET DEFAULT nextval('public.document_validation_results_id_seq'::regclass);


--
-- Name: domicilio_clients id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients ALTER COLUMN id SET DEFAULT nextval('public.domicilio_clients_id_seq'::regclass);


--
-- Name: domicilio_communications id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications ALTER COLUMN id SET DEFAULT nextval('public.domicilio_communications_id_seq'::regclass);


--
-- Name: domicilio_credentials id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials ALTER COLUMN id SET DEFAULT nextval('public.domicilio_credentials_id_seq'::regclass);


--
-- Name: domicilio_openings id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_openings ALTER COLUMN id SET DEFAULT nextval('public.domicilio_openings_id_seq'::regclass);


--
-- Name: domicilio_representatives id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives ALTER COLUMN id SET DEFAULT nextval('public.domicilio_representatives_id_seq'::regclass);


--
-- Name: economic_indices id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.economic_indices ALTER COLUMN id SET DEFAULT nextval('public.economic_indices_id_seq'::regclass);


--
-- Name: expert_examinations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations ALTER COLUMN id SET DEFAULT nextval('public.expert_examinations_id_seq'::regclass);


--
-- Name: export_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.export_logs ALTER COLUMN id SET DEFAULT nextval('public.export_logs_id_seq'::regclass);


--
-- Name: failed_jobs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs ALTER COLUMN id SET DEFAULT nextval('public.failed_jobs_id_seq'::regclass);


--
-- Name: fee_retention_authorizations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations ALTER COLUMN id SET DEFAULT nextval('public.fee_retention_authorizations_id_seq'::regclass);


--
-- Name: filing_proofs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs ALTER COLUMN id SET DEFAULT nextval('public.filing_proofs_id_seq'::regclass);


--
-- Name: finance_accounts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_accounts ALTER COLUMN id SET DEFAULT nextval('public.finance_accounts_id_seq'::regclass);


--
-- Name: finance_budget_lines id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines ALTER COLUMN id SET DEFAULT nextval('public.finance_budget_lines_id_seq'::regclass);


--
-- Name: finance_budgets id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets ALTER COLUMN id SET DEFAULT nextval('public.finance_budgets_id_seq'::regclass);


--
-- Name: finance_categories id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_categories ALTER COLUMN id SET DEFAULT nextval('public.finance_categories_id_seq'::regclass);


--
-- Name: finance_charge_settlements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charge_settlements ALTER COLUMN id SET DEFAULT nextval('public.finance_charge_settlements_id_seq'::regclass);


--
-- Name: finance_charges id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges ALTER COLUMN id SET DEFAULT nextval('public.finance_charges_id_seq'::regclass);


--
-- Name: finance_entries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries ALTER COLUMN id SET DEFAULT nextval('public.finance_entries_id_seq'::regclass);


--
-- Name: finance_title_charges id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_charges ALTER COLUMN id SET DEFAULT nextval('public.finance_title_charges_id_seq'::regclass);


--
-- Name: finance_title_settlements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements ALTER COLUMN id SET DEFAULT nextval('public.finance_title_settlements_id_seq'::regclass);


--
-- Name: finance_titles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles ALTER COLUMN id SET DEFAULT nextval('public.finance_titles_id_seq'::regclass);


--
-- Name: firm_memories id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories ALTER COLUMN id SET DEFAULT nextval('public.firm_memories_id_seq'::regclass);


--
-- Name: firm_security_policies id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_security_policies ALTER COLUMN id SET DEFAULT nextval('public.firm_security_policies_id_seq'::regclass);


--
-- Name: firm_site_themes id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_site_themes ALTER COLUMN id SET DEFAULT nextval('public.firm_site_themes_id_seq'::regclass);


--
-- Name: firm_tax_profiles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_tax_profiles ALTER COLUMN id SET DEFAULT nextval('public.firm_tax_profiles_id_seq'::regclass);


--
-- Name: firm_user id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user ALTER COLUMN id SET DEFAULT nextval('public.firm_user_id_seq'::regclass);


--
-- Name: firms id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firms ALTER COLUMN id SET DEFAULT nextval('public.firms_id_seq'::regclass);


--
-- Name: hearings id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings ALTER COLUMN id SET DEFAULT nextval('public.hearings_id_seq'::regclass);


--
-- Name: in_app_notifications id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.in_app_notifications ALTER COLUMN id SET DEFAULT nextval('public.in_app_notifications_id_seq'::regclass);


--
-- Name: invoice_items id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items ALTER COLUMN id SET DEFAULT nextval('public.invoice_items_id_seq'::regclass);


--
-- Name: invoices id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices ALTER COLUMN id SET DEFAULT nextval('public.invoices_id_seq'::regclass);


--
-- Name: jobs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs ALTER COLUMN id SET DEFAULT nextval('public.jobs_id_seq'::regclass);


--
-- Name: legal_cases id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases ALTER COLUMN id SET DEFAULT nextval('public.legal_cases_id_seq'::regclass);


--
-- Name: lgpd_governance_records id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records ALTER COLUMN id SET DEFAULT nextval('public.lgpd_governance_records_id_seq'::regclass);


--
-- Name: login_attempts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.login_attempts ALTER COLUMN id SET DEFAULT nextval('public.login_attempts_id_seq'::regclass);


--
-- Name: member_oab_registrations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.member_oab_registrations ALTER COLUMN id SET DEFAULT nextval('public.member_oab_registrations_id_seq'::regclass);


--
-- Name: migrations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.migrations ALTER COLUMN id SET DEFAULT nextval('public.migrations_id_seq'::regclass);


--
-- Name: payment_event_tasks id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_event_tasks ALTER COLUMN id SET DEFAULT nextval('public.payment_event_tasks_id_seq'::regclass);


--
-- Name: payment_provider_connections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections ALTER COLUMN id SET DEFAULT nextval('public.payment_provider_connections_id_seq'::regclass);


--
-- Name: payment_webhook_inbox id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_webhook_inbox ALTER COLUMN id SET DEFAULT nextval('public.payment_webhook_inbox_id_seq'::regclass);


--
-- Name: permissions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.permissions ALTER COLUMN id SET DEFAULT nextval('public.permissions_id_seq'::regclass);


--
-- Name: portal_accesses id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses ALTER COLUMN id SET DEFAULT nextval('public.portal_accesses_id_seq'::regclass);


--
-- Name: portal_audit_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_audit_logs ALTER COLUMN id SET DEFAULT nextval('public.portal_audit_logs_id_seq'::regclass);


--
-- Name: portal_login_tokens id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_login_tokens ALTER COLUMN id SET DEFAULT nextval('public.portal_login_tokens_id_seq'::regclass);


--
-- Name: portal_sessions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_sessions ALTER COLUMN id SET DEFAULT nextval('public.portal_sessions_id_seq'::regclass);


--
-- Name: process_monitors id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors ALTER COLUMN id SET DEFAULT nextval('public.process_monitors_id_seq'::regclass);


--
-- Name: process_movements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements ALTER COLUMN id SET DEFAULT nextval('public.process_movements_id_seq'::regclass);


--
-- Name: profile_permission id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profile_permission ALTER COLUMN id SET DEFAULT nextval('public.profile_permission_id_seq'::regclass);


--
-- Name: profiles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profiles ALTER COLUMN id SET DEFAULT nextval('public.profiles_id_seq'::regclass);


--
-- Name: proposal_templates id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposal_templates ALTER COLUMN id SET DEFAULT nextval('public.proposal_templates_id_seq'::regclass);


--
-- Name: proposals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals ALTER COLUMN id SET DEFAULT nextval('public.proposals_id_seq'::regclass);


--
-- Name: publication_deadlines id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines ALTER COLUMN id SET DEFAULT nextval('public.publication_deadlines_id_seq'::regclass);


--
-- Name: publication_import_runs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_import_runs ALTER COLUMN id SET DEFAULT nextval('public.publication_import_runs_id_seq'::regclass);


--
-- Name: publication_reviews id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews ALTER COLUMN id SET DEFAULT nextval('public.publication_reviews_id_seq'::regclass);


--
-- Name: publication_revisions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_revisions ALTER COLUMN id SET DEFAULT nextval('public.publication_revisions_id_seq'::regclass);


--
-- Name: publications id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications ALTER COLUMN id SET DEFAULT nextval('public.publications_id_seq'::regclass);


--
-- Name: rag_chunks id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rag_chunks ALTER COLUMN id SET DEFAULT nextval('public.rag_chunks_id_seq'::regclass);


--
-- Name: rate_bands id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_bands ALTER COLUMN id SET DEFAULT nextval('public.rate_bands_id_seq'::regclass);


--
-- Name: sealed_case_views id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sealed_case_views ALTER COLUMN id SET DEFAULT nextval('public.sealed_case_views_id_seq'::regclass);


--
-- Name: seccional_fee_minimums id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.seccional_fee_minimums ALTER COLUMN id SET DEFAULT nextval('public.seccional_fee_minimums_id_seq'::regclass);


--
-- Name: security_incident_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incident_events ALTER COLUMN id SET DEFAULT nextval('public.security_incident_events_id_seq'::regclass);


--
-- Name: security_incidents id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incidents ALTER COLUMN id SET DEFAULT nextval('public.security_incidents_id_seq'::regclass);


--
-- Name: signature_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_events ALTER COLUMN id SET DEFAULT nextval('public.signature_events_id_seq'::regclass);


--
-- Name: signature_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests ALTER COLUMN id SET DEFAULT nextval('public.signature_requests_id_seq'::regclass);


--
-- Name: signature_signers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers ALTER COLUMN id SET DEFAULT nextval('public.signature_signers_id_seq'::regclass);


--
-- Name: sod_overrides id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sod_overrides ALTER COLUMN id SET DEFAULT nextval('public.sod_overrides_id_seq'::regclass);


--
-- Name: stagnation_alerts id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts ALTER COLUMN id SET DEFAULT nextval('public.stagnation_alerts_id_seq'::regclass);


--
-- Name: stagnation_rules id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_rules ALTER COLUMN id SET DEFAULT nextval('public.stagnation_rules_id_seq'::regclass);


--
-- Name: sucumbencia_split_agreements id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements ALTER COLUMN id SET DEFAULT nextval('public.sucumbencia_split_agreements_id_seq'::regclass);


--
-- Name: tasks id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks ALTER COLUMN id SET DEFAULT nextval('public.tasks_id_seq'::regclass);


--
-- Name: tax_period_confirmations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_period_confirmations ALTER COLUMN id SET DEFAULT nextval('public.tax_period_confirmations_id_seq'::regclass);


--
-- Name: time_entries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries ALTER COLUMN id SET DEFAULT nextval('public.time_entries_id_seq'::regclass);


--
-- Name: user_two_factor id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_two_factor ALTER COLUMN id SET DEFAULT nextval('public.user_two_factor_id_seq'::regclass);


--
-- Name: users id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);


--
-- Name: vault_access_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_access_logs ALTER COLUMN id SET DEFAULT nextval('public.vault_access_logs_id_seq'::regclass);


--
-- Name: vault_disposal_request_items id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_request_items ALTER COLUMN id SET DEFAULT nextval('public.vault_disposal_request_items_id_seq'::regclass);


--
-- Name: vault_disposal_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests ALTER COLUMN id SET DEFAULT nextval('public.vault_disposal_requests_id_seq'::regclass);


--
-- Name: vault_disposal_terms id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_terms ALTER COLUMN id SET DEFAULT nextval('public.vault_disposal_terms_id_seq'::regclass);


--
-- Name: vault_document_lifecycle_logs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_lifecycle_logs ALTER COLUMN id SET DEFAULT nextval('public.vault_document_lifecycle_logs_id_seq'::regclass);


--
-- Name: vault_document_versions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions ALTER COLUMN id SET DEFAULT nextval('public.vault_document_versions_id_seq'::regclass);


--
-- Name: vault_documents id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents ALTER COLUMN id SET DEFAULT nextval('public.vault_documents_id_seq'::regclass);


--
-- Name: vault_retention_policies id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_retention_policies ALTER COLUMN id SET DEFAULT nextval('public.vault_retention_policies_id_seq'::regclass);


--
-- Name: whatsapp_connections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections ALTER COLUMN id SET DEFAULT nextval('public.whatsapp_connections_id_seq'::regclass);


--
-- Name: whatsapp_messages id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages ALTER COLUMN id SET DEFAULT nextval('public.whatsapp_messages_id_seq'::regclass);


--
-- Name: whatsapp_threads id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_threads ALTER COLUMN id SET DEFAULT nextval('public.whatsapp_threads_id_seq'::regclass);


--
-- Name: whatsapp_webhook_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_webhook_events ALTER COLUMN id SET DEFAULT nextval('public.whatsapp_webhook_events_id_seq'::regclass);


--
-- Name: access_reviews access_reviews_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_reviews
    ADD CONSTRAINT access_reviews_pkey PRIMARY KEY (id);


--
-- Name: activity_log activity_log_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.activity_log
    ADD CONSTRAINT activity_log_pkey PRIMARY KEY (id);


--
-- Name: agent_messages agent_messages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages
    ADD CONSTRAINT agent_messages_pkey PRIMARY KEY (id);


--
-- Name: agent_plan_revisions agent_plan_revisions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_plan_revisions
    ADD CONSTRAINT agent_plan_revisions_pkey PRIMARY KEY (id);


--
-- Name: agent_proposals agent_proposals_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: agent_proposals agent_proposals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_pkey PRIMARY KEY (id);


--
-- Name: agent_run_attachments agent_run_attachments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments
    ADD CONSTRAINT agent_run_attachments_pkey PRIMARY KEY (id);


--
-- Name: agent_runs agent_runs_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: agent_runs agent_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_pkey PRIMARY KEY (id);


--
-- Name: agent_sessions agent_sessions_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions
    ADD CONSTRAINT agent_sessions_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: agent_sessions agent_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions
    ADD CONSTRAINT agent_sessions_pkey PRIMARY KEY (id);


--
-- Name: agent_subtasks agent_subtasks_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_subtasks
    ADD CONSTRAINT agent_subtasks_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: agent_subtasks agent_subtasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_subtasks
    ADD CONSTRAINT agent_subtasks_pkey PRIMARY KEY (id);


--
-- Name: agent_tool_call_cases agent_tool_call_cases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_cases
    ADD CONSTRAINT agent_tool_call_cases_pkey PRIMARY KEY (firm_id, tool_call_id, legal_case_id);


--
-- Name: agent_tool_call_sources agent_tool_call_sources_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_sources
    ADD CONSTRAINT agent_tool_call_sources_pkey PRIMARY KEY (firm_id, tool_call_id, source_type, source_id);


--
-- Name: agent_tool_calls agent_tool_calls_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls
    ADD CONSTRAINT agent_tool_calls_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: agent_tool_calls agent_tool_calls_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls
    ADD CONSTRAINT agent_tool_calls_pkey PRIMARY KEY (id);


--
-- Name: ai_usage_events ai_usage_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ai_usage_events
    ADD CONSTRAINT ai_usage_events_pkey PRIMARY KEY (id);


--
-- Name: appointments appointments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments
    ADD CONSTRAINT appointments_pkey PRIMARY KEY (id);


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_pkey PRIMARY KEY (id);


--
-- Name: bank_statement_imports bank_statement_imports_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports
    ADD CONSTRAINT bank_statement_imports_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: bank_statement_imports bank_statement_imports_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports
    ADD CONSTRAINT bank_statement_imports_pkey PRIMARY KEY (id);


--
-- Name: bank_statement_lines bank_statement_lines_firm_id_account_id_bank_txn_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_firm_id_account_id_bank_txn_id_key UNIQUE (firm_id, account_id, bank_txn_id);


--
-- Name: bank_statement_lines bank_statement_lines_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: bank_statement_lines bank_statement_lines_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_pkey PRIMARY KEY (id);


--
-- Name: break_glass_requests break_glass_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests
    ADD CONSTRAINT break_glass_requests_pkey PRIMARY KEY (id);


--
-- Name: cache_locks cache_locks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cache_locks
    ADD CONSTRAINT cache_locks_pkey PRIMARY KEY (key);


--
-- Name: cache cache_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cache
    ADD CONSTRAINT cache_pkey PRIMARY KEY (key);


--
-- Name: caderno_runs caderno_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.caderno_runs
    ADD CONSTRAINT caderno_runs_pkey PRIMARY KEY (id);


--
-- Name: calendar_entries calendar_entries_entry_key_revision_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_entry_key_revision_unique UNIQUE (entry_key, revision);


--
-- Name: calendar_entries calendar_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_pkey PRIMARY KEY (id);


--
-- Name: case_billing_configs case_billing_configs_firm_id_legal_case_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_billing_configs
    ADD CONSTRAINT case_billing_configs_firm_id_legal_case_id_key UNIQUE (firm_id, legal_case_id);


--
-- Name: case_billing_configs case_billing_configs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_billing_configs
    ADD CONSTRAINT case_billing_configs_pkey PRIMARY KEY (id);


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursements_pkey PRIMARY KEY (id);


--
-- Name: case_expense_payment_links case_expense_payment_links_firm_id_expense_id_entry_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_payment_links
    ADD CONSTRAINT case_expense_payment_links_firm_id_expense_id_entry_id_key UNIQUE (firm_id, expense_id, entry_id);


--
-- Name: case_expense_payment_links case_expense_payment_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_payment_links
    ADD CONSTRAINT case_expense_payment_links_pkey PRIMARY KEY (firm_id, entry_id);


--
-- Name: case_expense_receipt_deletion_outbox case_expense_receipt_deletion_outbox_firm_id_storage_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipt_deletion_outbox
    ADD CONSTRAINT case_expense_receipt_deletion_outbox_firm_id_storage_key_key UNIQUE (firm_id, storage_key);


--
-- Name: case_expense_receipt_deletion_outbox case_expense_receipt_deletion_outbox_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipt_deletion_outbox
    ADD CONSTRAINT case_expense_receipt_deletion_outbox_pkey PRIMARY KEY (id);


--
-- Name: case_expense_receipts case_expense_receipts_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipts
    ADD CONSTRAINT case_expense_receipts_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_expense_receipts case_expense_receipts_firm_id_storage_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipts
    ADD CONSTRAINT case_expense_receipts_firm_id_storage_key_key UNIQUE (firm_id, storage_key);


--
-- Name: case_expense_receipts case_expense_receipts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipts
    ADD CONSTRAINT case_expense_receipts_pkey PRIMARY KEY (id);


--
-- Name: case_expense_settlement_allocations case_expense_settlement_allocations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_settlement_allocations
    ADD CONSTRAINT case_expense_settlement_allocations_pkey PRIMARY KEY (firm_id, settlement_id, expense_id);


--
-- Name: case_expense_title_links case_expense_title_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_title_links
    ADD CONSTRAINT case_expense_title_links_pkey PRIMARY KEY (firm_id, expense_id, title_id);


--
-- Name: case_expenses case_expenses_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_expenses case_expenses_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_pkey PRIMARY KEY (id);


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_legal_case_id_version_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_legal_case_id_version_key UNIQUE (firm_id, legal_case_id, version);


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_supersedes_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_supersedes_id_key UNIQUE (firm_id, supersedes_id);


--
-- Name: case_fee_agreements case_fee_agreements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_pkey PRIMARY KEY (id);


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_event_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_event_id_key UNIQUE (firm_id, event_id);


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_pkey PRIMARY KEY (id);


--
-- Name: case_fee_distributions case_fee_distributions_firm_id_finance_title_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_firm_id_finance_title_id_key UNIQUE (firm_id, finance_title_id);


--
-- Name: case_fee_distributions case_fee_distributions_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_distributions case_fee_distributions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_pkey PRIMARY KEY (id);


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_finance_title_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_finance_title_id_key UNIQUE (firm_id, finance_title_id);


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_event_titles case_fee_event_titles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_pkey PRIMARY KEY (id);


--
-- Name: case_fee_event_transitions case_fee_event_transitions_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_transitions
    ADD CONSTRAINT case_fee_event_transitions_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_event_transitions case_fee_event_transitions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_transitions
    ADD CONSTRAINT case_fee_event_transitions_pkey PRIMARY KEY (id);


--
-- Name: case_fee_events case_fee_events_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_events case_fee_events_firm_id_receivable_title_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_receivable_title_id_key UNIQUE (firm_id, receivable_title_id);


--
-- Name: case_fee_events case_fee_events_firm_id_settlement_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_settlement_id_key UNIQUE (firm_id, settlement_id);


--
-- Name: case_fee_events case_fee_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_pkey PRIMARY KEY (id);


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_firm_id_event_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_firm_id_event_id_key UNIQUE (firm_id, event_id);


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_pkey PRIMARY KEY (id);


--
-- Name: case_members case_members_legal_case_id_user_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_legal_case_id_user_id_unique UNIQUE (legal_case_id, user_id);


--
-- Name: case_members case_members_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_pkey PRIMARY KEY (id);


--
-- Name: case_rate_overrides case_rate_overrides_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_rate_overrides
    ADD CONSTRAINT case_rate_overrides_pkey PRIMARY KEY (firm_id, legal_case_id, rate_band_id);


--
-- Name: channel_capture_entries channel_capture_entries_firm_id_channel_external_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_firm_id_channel_external_id_unique UNIQUE (firm_id, channel, external_id);


--
-- Name: channel_capture_entries channel_capture_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_pkey PRIMARY KEY (id);


--
-- Name: channel_capture_hourly_caps channel_capture_hourly_caps_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_hourly_caps
    ADD CONSTRAINT channel_capture_hourly_caps_pkey PRIMARY KEY (firm_id, channel, source_key, window_hour);


--
-- Name: client_fund_bank_details client_fund_bank_details_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_bank_details
    ADD CONSTRAINT client_fund_bank_details_pkey PRIMARY KEY (firm_id, contact_id);


--
-- Name: client_fund_critical_tasks client_fund_critical_tasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_critical_tasks
    ADD CONSTRAINT client_fund_critical_tasks_pkey PRIMARY KEY (firm_id, receipt_id);


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_receipt_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_receipt_id_key UNIQUE (firm_id, receipt_id);


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_reversal_entry_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_reversal_entry_id_key UNIQUE (firm_id, reversal_entry_id);


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_pkey PRIMARY KEY (id);


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_entry_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_entry_id_key UNIQUE (firm_id, entry_id);


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: client_fund_receipts client_fund_receipts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_pkey PRIMARY KEY (id);


--
-- Name: client_fund_statement_counters client_fund_statement_counters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_counters
    ADD CONSTRAINT client_fund_statement_counters_pkey PRIMARY KEY (firm_id, year);


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_expenses
    ADD CONSTRAINT client_fund_statement_expenses_pkey PRIMARY KEY (firm_id, statement_id, expense_id);


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_firm_id_settlement_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_fee_settlements
    ADD CONSTRAINT client_fund_statement_fee_settlements_firm_id_settlement_id_key UNIQUE (firm_id, settlement_id);


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_fee_settlements
    ADD CONSTRAINT client_fund_statement_fee_settlements_pkey PRIMARY KEY (firm_id, statement_id, title_id);


--
-- Name: client_fund_statement_items client_fund_statement_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_pkey PRIMARY KEY (id);


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals
    ADD CONSTRAINT client_fund_statement_reversals_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_firm_id_statement_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals
    ADD CONSTRAINT client_fund_statement_reversals_firm_id_statement_id_key UNIQUE (firm_id, statement_id);


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals
    ADD CONSTRAINT client_fund_statement_reversals_pkey PRIMARY KEY (id);


--
-- Name: client_fund_statements client_fund_statements_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: client_fund_statements client_fund_statements_firm_id_year_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_year_number_key UNIQUE (firm_id, year, number);


--
-- Name: client_fund_statements client_fund_statements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_pkey PRIMARY KEY (id);


--
-- Name: collection_outbox collection_outbox_firm_id_reminder_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox
    ADD CONSTRAINT collection_outbox_firm_id_reminder_id_key UNIQUE (firm_id, reminder_id);


--
-- Name: collection_outbox collection_outbox_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox
    ADD CONSTRAINT collection_outbox_pkey PRIMARY KEY (id);


--
-- Name: collection_reminders collection_reminders_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reminders
    ADD CONSTRAINT collection_reminders_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: collection_reminders collection_reminders_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reminders
    ADD CONSTRAINT collection_reminders_pkey PRIMARY KEY (id);


--
-- Name: confidential_access_logs confidential_access_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.confidential_access_logs
    ADD CONSTRAINT confidential_access_logs_pkey PRIMARY KEY (id);


--
-- Name: conflict_clearances conflict_clearances_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.conflict_clearances
    ADD CONSTRAINT conflict_clearances_pkey PRIMARY KEY (id);


--
-- Name: connector_audit_logs connector_audit_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_audit_logs
    ADD CONSTRAINT connector_audit_logs_pkey PRIMARY KEY (id);


--
-- Name: connector_connections connector_connections_firm_id_user_id_provider_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_connections
    ADD CONSTRAINT connector_connections_firm_id_user_id_provider_key UNIQUE (firm_id, user_id, provider);


--
-- Name: connector_connections connector_connections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_connections
    ADD CONSTRAINT connector_connections_pkey PRIMARY KEY (id);


--
-- Name: connector_oauth_states connector_oauth_states_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_oauth_states
    ADD CONSTRAINT connector_oauth_states_pkey PRIMARY KEY (id);


--
-- Name: connector_oauth_states connector_oauth_states_state_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_oauth_states
    ADD CONSTRAINT connector_oauth_states_state_hash_key UNIQUE (state_hash);


--
-- Name: contact_consents contact_consents_firm_id_contact_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_firm_id_contact_id_id_key UNIQUE (firm_id, contact_id, id);


--
-- Name: contact_consents contact_consents_firm_id_contact_id_purpose_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_firm_id_contact_id_purpose_id_key UNIQUE (firm_id, contact_id, purpose, id);


--
-- Name: contact_consents contact_consents_grant_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_grant_id_key UNIQUE (grant_id);


--
-- Name: contact_consents contact_consents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_pkey PRIMARY KEY (id);


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_corrects_interactio_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_corrects_interactio_key UNIQUE (firm_id, contact_id, corrects_interaction_id);


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_id_key UNIQUE (firm_id, contact_id, id);


--
-- Name: contact_interactions contact_interactions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_pkey PRIMARY KEY (id);


--
-- Name: contacts contacts_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contacts
    ADD CONSTRAINT contacts_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: contacts contacts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contacts
    ADD CONSTRAINT contacts_pkey PRIMARY KEY (id);


--
-- Name: court_calendar_years court_calendar_years_court_id_year_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_calendar_years
    ADD CONSTRAINT court_calendar_years_court_id_year_unique UNIQUE (court_id, year);


--
-- Name: court_calendar_years court_calendar_years_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_calendar_years
    ADD CONSTRAINT court_calendar_years_pkey PRIMARY KEY (id);


--
-- Name: court_credentials court_credentials_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials
    ADD CONSTRAINT court_credentials_pkey PRIMARY KEY (id);


--
-- Name: court_units court_units_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_units
    ADD CONSTRAINT court_units_pkey PRIMARY KEY (id);


--
-- Name: courts courts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.courts
    ADD CONSTRAINT courts_pkey PRIMARY KEY (id);


--
-- Name: courts courts_segment_tribunal_code_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.courts
    ADD CONSTRAINT courts_segment_tribunal_code_unique UNIQUE (segment, tribunal_code);


--
-- Name: crm_conflict_records crm_conflict_records_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crm_conflict_records
    ADD CONSTRAINT crm_conflict_records_pkey PRIMARY KEY (id);


--
-- Name: crm_funnel_aggregates crm_funnel_aggregates_firm_id_period_month_practice_area_so_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crm_funnel_aggregates
    ADD CONSTRAINT crm_funnel_aggregates_firm_id_period_month_practice_area_so_key UNIQUE NULLS NOT DISTINCT (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id);


--
-- Name: data_subject_request_events data_subject_request_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_request_events
    ADD CONSTRAINT data_subject_request_events_pkey PRIMARY KEY (id);


--
-- Name: data_subject_requests data_subject_requests_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: data_subject_requests data_subject_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_pkey PRIMARY KEY (id);


--
-- Name: deadline_reviews deadline_reviews_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews
    ADD CONSTRAINT deadline_reviews_pkey PRIMARY KEY (id);


--
-- Name: deadlines deadlines_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines
    ADD CONSTRAINT deadlines_pkey PRIMARY KEY (id);


--
-- Name: djen_tribunals djen_tribunals_acronym_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.djen_tribunals
    ADD CONSTRAINT djen_tribunals_acronym_unique UNIQUE (acronym);


--
-- Name: djen_tribunals djen_tribunals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.djen_tribunals
    ADD CONSTRAINT djen_tribunals_pkey PRIMARY KEY (id);


--
-- Name: document_clause_versions document_clause_versions_number_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clause_versions
    ADD CONSTRAINT document_clause_versions_number_unique UNIQUE (clause_id, version_number);


--
-- Name: document_clause_versions document_clause_versions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clause_versions
    ADD CONSTRAINT document_clause_versions_pkey PRIMARY KEY (id);


--
-- Name: document_clauses document_clauses_firm_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clauses
    ADD CONSTRAINT document_clauses_firm_id_unique UNIQUE (firm_id, id);


--
-- Name: document_clauses document_clauses_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clauses
    ADD CONSTRAINT document_clauses_pkey PRIMARY KEY (id);


--
-- Name: document_generations document_generations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_generations
    ADD CONSTRAINT document_generations_pkey PRIMARY KEY (id);


--
-- Name: document_generations document_generations_request_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_generations
    ADD CONSTRAINT document_generations_request_unique UNIQUE (firm_id, request_id);


--
-- Name: document_obligation_alerts document_obligation_alerts_firm_id_obligation_id_due_on_slo_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_alerts
    ADD CONSTRAINT document_obligation_alerts_firm_id_obligation_id_due_on_slo_key UNIQUE (firm_id, obligation_id, due_on, slot);


--
-- Name: document_obligation_alerts document_obligation_alerts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_alerts
    ADD CONSTRAINT document_obligation_alerts_pkey PRIMARY KEY (id);


--
-- Name: document_obligation_events document_obligation_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_events
    ADD CONSTRAINT document_obligation_events_pkey PRIMARY KEY (id);


--
-- Name: document_obligations document_obligations_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: document_obligations document_obligations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_pkey PRIMARY KEY (id);


--
-- Name: document_requirements document_requirements_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: document_requirements document_requirements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_pkey PRIMARY KEY (id);


--
-- Name: document_template_publications document_template_publications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_publications
    ADD CONSTRAINT document_template_publications_pkey PRIMARY KEY (id);


--
-- Name: document_template_versions document_template_versions_number_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_versions
    ADD CONSTRAINT document_template_versions_number_unique UNIQUE (template_id, version_number);


--
-- Name: document_template_versions document_template_versions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_versions
    ADD CONSTRAINT document_template_versions_pkey PRIMARY KEY (id);


--
-- Name: document_templates document_templates_firm_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_templates
    ADD CONSTRAINT document_templates_firm_id_unique UNIQUE (firm_id, id);


--
-- Name: document_templates document_templates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_templates
    ADD CONSTRAINT document_templates_pkey PRIMARY KEY (id);


--
-- Name: document_validation_results document_validation_results_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results
    ADD CONSTRAINT document_validation_results_pkey PRIMARY KEY (id);


--
-- Name: domicilio_clients domicilio_clients_firm_id_cnpj_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_firm_id_cnpj_unique UNIQUE (firm_id, cnpj);


--
-- Name: domicilio_clients domicilio_clients_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_pkey PRIMARY KEY (id);


--
-- Name: domicilio_communications domicilio_communications_domicilio_client_id_source_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_domicilio_client_id_source_id_unique UNIQUE (domicilio_client_id, source_id);


--
-- Name: domicilio_communications domicilio_communications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_pkey PRIMARY KEY (id);


--
-- Name: domicilio_credentials domicilio_credentials_domicilio_client_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials
    ADD CONSTRAINT domicilio_credentials_domicilio_client_id_unique UNIQUE (domicilio_client_id);


--
-- Name: domicilio_credentials domicilio_credentials_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials
    ADD CONSTRAINT domicilio_credentials_pkey PRIMARY KEY (id);


--
-- Name: domicilio_openings domicilio_openings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_openings
    ADD CONSTRAINT domicilio_openings_pkey PRIMARY KEY (id);


--
-- Name: domicilio_representatives domicilio_representatives_domicilio_client_id_user_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_domicilio_client_id_user_id_unique UNIQUE (domicilio_client_id, user_id);


--
-- Name: domicilio_representatives domicilio_representatives_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_pkey PRIMARY KEY (id);


--
-- Name: economic_indices economic_indices_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.economic_indices
    ADD CONSTRAINT economic_indices_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: economic_indices economic_indices_firm_id_series_month_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.economic_indices
    ADD CONSTRAINT economic_indices_firm_id_series_month_key UNIQUE (firm_id, series, month);


--
-- Name: economic_indices economic_indices_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.economic_indices
    ADD CONSTRAINT economic_indices_pkey PRIMARY KEY (id);


--
-- Name: expert_examinations expert_examinations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations
    ADD CONSTRAINT expert_examinations_pkey PRIMARY KEY (id);


--
-- Name: export_logs export_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.export_logs
    ADD CONSTRAINT export_logs_pkey PRIMARY KEY (id);


--
-- Name: failed_jobs failed_jobs_job_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_job_id_unique UNIQUE (job_id);


--
-- Name: failed_jobs failed_jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_pkey PRIMARY KEY (id);


--
-- Name: fee_retention_authorizations fee_retention_authorizations_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: fee_retention_authorizations fee_retention_authorizations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_pkey PRIMARY KEY (id);


--
-- Name: filing_proofs filing_proofs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs
    ADD CONSTRAINT filing_proofs_pkey PRIMARY KEY (id);


--
-- Name: finance_accounts finance_accounts_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_accounts
    ADD CONSTRAINT finance_accounts_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_accounts finance_accounts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_accounts
    ADD CONSTRAINT finance_accounts_pkey PRIMARY KEY (id);


--
-- Name: finance_budget_lines finance_budget_lines_firm_id_budget_id_category_id_month_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines
    ADD CONSTRAINT finance_budget_lines_firm_id_budget_id_category_id_month_key UNIQUE (firm_id, budget_id, category_id, month);


--
-- Name: finance_budget_lines finance_budget_lines_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines
    ADD CONSTRAINT finance_budget_lines_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_budget_lines finance_budget_lines_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines
    ADD CONSTRAINT finance_budget_lines_pkey PRIMARY KEY (id);


--
-- Name: finance_budgets finance_budgets_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets
    ADD CONSTRAINT finance_budgets_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_budgets finance_budgets_firm_id_year_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets
    ADD CONSTRAINT finance_budgets_firm_id_year_key UNIQUE (firm_id, year);


--
-- Name: finance_budgets finance_budgets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets
    ADD CONSTRAINT finance_budgets_pkey PRIMARY KEY (id);


--
-- Name: finance_categories finance_categories_firm_id_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_categories
    ADD CONSTRAINT finance_categories_firm_id_code_key UNIQUE (firm_id, code);


--
-- Name: finance_categories finance_categories_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_categories
    ADD CONSTRAINT finance_categories_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_categories finance_categories_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_categories
    ADD CONSTRAINT finance_categories_pkey PRIMARY KEY (id);


--
-- Name: finance_charge_settlements finance_charge_settlements_firm_id_provider_provider_paymen_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charge_settlements
    ADD CONSTRAINT finance_charge_settlements_firm_id_provider_provider_paymen_key UNIQUE (firm_id, provider, provider_payment_id, kind);


--
-- Name: finance_charge_settlements finance_charge_settlements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charge_settlements
    ADD CONSTRAINT finance_charge_settlements_pkey PRIMARY KEY (id);


--
-- Name: finance_charges finance_charges_external_reference_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_external_reference_unique UNIQUE (firm_id, connection_id, external_reference);


--
-- Name: finance_charges finance_charges_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_charges finance_charges_firm_id_provider_provider_charge_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_firm_id_provider_provider_charge_id_key UNIQUE (firm_id, provider, provider_charge_id);


--
-- Name: finance_charges finance_charges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_pkey PRIMARY KEY (id);


--
-- Name: finance_contact_documents finance_contact_documents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_contact_documents
    ADD CONSTRAINT finance_contact_documents_pkey PRIMARY KEY (firm_id, contact_id);


--
-- Name: finance_entries finance_entries_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_entries finance_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_pkey PRIMARY KEY (id);


--
-- Name: finance_entry_links finance_entry_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entry_links
    ADD CONSTRAINT finance_entry_links_pkey PRIMARY KEY (entry_id);


--
-- Name: finance_title_charges finance_title_charges_firm_id_title_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_charges
    ADD CONSTRAINT finance_title_charges_firm_id_title_id_key UNIQUE (firm_id, title_id);


--
-- Name: finance_title_charges finance_title_charges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_charges
    ADD CONSTRAINT finance_title_charges_pkey PRIMARY KEY (id);


--
-- Name: finance_title_links finance_title_links_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_links
    ADD CONSTRAINT finance_title_links_pkey PRIMARY KEY (firm_id, title_id);


--
-- Name: finance_title_settlements finance_title_settlements_firm_id_entry_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_firm_id_entry_id_key UNIQUE (firm_id, entry_id);


--
-- Name: finance_title_settlements finance_title_settlements_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_title_settlements finance_title_settlements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_pkey PRIMARY KEY (id);


--
-- Name: finance_titles finance_titles_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: finance_titles finance_titles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_pkey PRIMARY KEY (id);


--
-- Name: firm_memories firm_memories_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: firm_memories firm_memories_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_pkey PRIMARY KEY (id);


--
-- Name: firm_security_policies firm_security_policies_firm_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_security_policies
    ADD CONSTRAINT firm_security_policies_firm_id_key UNIQUE (firm_id);


--
-- Name: firm_security_policies firm_security_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_security_policies
    ADD CONSTRAINT firm_security_policies_pkey PRIMARY KEY (id);


--
-- Name: firm_site_themes firm_site_themes_firm_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_site_themes
    ADD CONSTRAINT firm_site_themes_firm_id_key UNIQUE (firm_id);


--
-- Name: firm_site_themes firm_site_themes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_site_themes
    ADD CONSTRAINT firm_site_themes_pkey PRIMARY KEY (id);


--
-- Name: firm_tax_profiles firm_tax_profiles_firm_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_tax_profiles
    ADD CONSTRAINT firm_tax_profiles_firm_id_key UNIQUE (firm_id);


--
-- Name: firm_tax_profiles firm_tax_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_tax_profiles
    ADD CONSTRAINT firm_tax_profiles_pkey PRIMARY KEY (id);


--
-- Name: firm_user firm_user_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: firm_user firm_user_firm_id_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_firm_id_id_unique UNIQUE (firm_id, id);


--
-- Name: firm_user firm_user_firm_id_user_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_firm_id_user_id_unique UNIQUE (firm_id, user_id);


--
-- Name: firm_user firm_user_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_pkey PRIMARY KEY (id);


--
-- Name: firm_user_practice_areas firm_user_practice_areas_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user_practice_areas
    ADD CONSTRAINT firm_user_practice_areas_pkey PRIMARY KEY (firm_user_id, practice_area);


--
-- Name: firms firms_domain_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firms
    ADD CONSTRAINT firms_domain_unique UNIQUE (domain);


--
-- Name: firms firms_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firms
    ADD CONSTRAINT firms_pkey PRIMARY KEY (id);


--
-- Name: firms firms_slug_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firms
    ADD CONSTRAINT firms_slug_unique UNIQUE (slug);


--
-- Name: follow_ups follow_ups_firm_id_opportunity_id_sequence_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_opportunity_id_sequence_key UNIQUE (firm_id, opportunity_id, sequence);


--
-- Name: follow_ups follow_ups_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_pkey PRIMARY KEY (id);


--
-- Name: funnel_stages funnel_stages_firm_id_id_kind_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.funnel_stages
    ADD CONSTRAINT funnel_stages_firm_id_id_kind_key UNIQUE (firm_id, id, kind);


--
-- Name: funnel_stages funnel_stages_firm_id_kind_position_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.funnel_stages
    ADD CONSTRAINT funnel_stages_firm_id_kind_position_key UNIQUE (firm_id, kind, "position") DEFERRABLE;


--
-- Name: funnel_stages funnel_stages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.funnel_stages
    ADD CONSTRAINT funnel_stages_pkey PRIMARY KEY (id);


--
-- Name: hearings hearings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings
    ADD CONSTRAINT hearings_pkey PRIMARY KEY (id);


--
-- Name: in_app_notifications in_app_notifications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.in_app_notifications
    ADD CONSTRAINT in_app_notifications_pkey PRIMARY KEY (id);


--
-- Name: intake_checklist_items intake_checklist_items_firm_id_checklist_id_position_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_items
    ADD CONSTRAINT intake_checklist_items_firm_id_checklist_id_position_key UNIQUE (firm_id, checklist_id, "position");


--
-- Name: intake_checklist_items intake_checklist_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_items
    ADD CONSTRAINT intake_checklist_items_pkey PRIMARY KEY (id);


--
-- Name: intake_checklist_templates intake_checklist_templates_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_templates
    ADD CONSTRAINT intake_checklist_templates_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: intake_checklist_templates intake_checklist_templates_firm_id_seed_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_templates
    ADD CONSTRAINT intake_checklist_templates_firm_id_seed_key_key UNIQUE (firm_id, seed_key);


--
-- Name: intake_checklist_templates intake_checklist_templates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_templates
    ADD CONSTRAINT intake_checklist_templates_pkey PRIMARY KEY (id);


--
-- Name: intake_checklists intake_checklists_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklists
    ADD CONSTRAINT intake_checklists_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: intake_checklists intake_checklists_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklists
    ADD CONSTRAINT intake_checklists_pkey PRIMARY KEY (id);


--
-- Name: invoice_items invoice_items_expense_per_invoice_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_expense_per_invoice_unique UNIQUE (firm_id, invoice_id, case_expense_id);


--
-- Name: invoice_items invoice_items_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: invoice_items invoice_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_pkey PRIMARY KEY (id);


--
-- Name: invoices invoices_expense_receivable_title_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_expense_receivable_title_unique UNIQUE (firm_id, expense_receivable_title_id);


--
-- Name: invoices invoices_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: invoices invoices_firm_id_invoice_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_firm_id_invoice_number_key UNIQUE (firm_id, invoice_number);


--
-- Name: invoices invoices_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_pkey PRIMARY KEY (id);


--
-- Name: invoices invoices_receivable_title_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_receivable_title_unique UNIQUE (firm_id, receivable_title_id);


--
-- Name: job_batch_jobs job_batch_jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.job_batch_jobs
    ADD CONSTRAINT job_batch_jobs_pkey PRIMARY KEY (batch_id, job_id);


--
-- Name: job_batches job_batches_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.job_batches
    ADD CONSTRAINT job_batches_pkey PRIMARY KEY (id);


--
-- Name: jobs jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);


--
-- Name: legal_cases legal_cases_firm_id_id_finance_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_firm_id_id_finance_unique UNIQUE (firm_id, id);


--
-- Name: legal_cases legal_cases_firm_id_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_firm_id_id_unique UNIQUE (firm_id, id);


--
-- Name: legal_cases legal_cases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_pkey PRIMARY KEY (id);


--
-- Name: lgpd_governance_records lgpd_governance_records_firm_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records
    ADD CONSTRAINT lgpd_governance_records_firm_id_key UNIQUE (firm_id);


--
-- Name: lgpd_governance_records lgpd_governance_records_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records
    ADD CONSTRAINT lgpd_governance_records_pkey PRIMARY KEY (id);


--
-- Name: login_attempts login_attempts_email_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.login_attempts
    ADD CONSTRAINT login_attempts_email_hash_key UNIQUE (email_hash);


--
-- Name: login_attempts login_attempts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.login_attempts
    ADD CONSTRAINT login_attempts_pkey PRIMARY KEY (id);


--
-- Name: member_oab_registrations member_oab_registrations_firm_id_number_state_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.member_oab_registrations
    ADD CONSTRAINT member_oab_registrations_firm_id_number_state_unique UNIQUE (firm_id, number, state);


--
-- Name: member_oab_registrations member_oab_registrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.member_oab_registrations
    ADD CONSTRAINT member_oab_registrations_pkey PRIMARY KEY (id);


--
-- Name: migrations migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.migrations
    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);


--
-- Name: opportunities opportunities_firm_id_contact_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_contact_id_id_key UNIQUE (firm_id, contact_id, id);


--
-- Name: opportunities opportunities_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: opportunities opportunities_firm_id_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_id_unique UNIQUE (firm_id, id);


--
-- Name: opportunities opportunities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_pkey PRIMARY KEY (id);


--
-- Name: opportunity_opposing_parties opportunity_opposing_parties_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunity_opposing_parties
    ADD CONSTRAINT opportunity_opposing_parties_pkey PRIMARY KEY (id);


--
-- Name: payment_event_tasks payment_event_tasks_charge_task_kind_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_event_tasks
    ADD CONSTRAINT payment_event_tasks_charge_task_kind_unique UNIQUE (firm_id, charge_id, task_kind);


--
-- Name: payment_event_tasks payment_event_tasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_event_tasks
    ADD CONSTRAINT payment_event_tasks_pkey PRIMARY KEY (id);


--
-- Name: payment_provider_connections payment_provider_connections_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: payment_provider_connections payment_provider_connections_firm_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_firm_id_key UNIQUE (firm_id);


--
-- Name: payment_provider_connections payment_provider_connections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_pkey PRIMARY KEY (id);


--
-- Name: payment_provider_connections payment_provider_connections_public_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_public_id_key UNIQUE (public_id);


--
-- Name: payment_secret_reveals payment_secret_reveals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_secret_reveals
    ADD CONSTRAINT payment_secret_reveals_pkey PRIMARY KEY (id);


--
-- Name: payment_webhook_inbox payment_webhook_inbox_firm_id_provider_provider_event_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_webhook_inbox
    ADD CONSTRAINT payment_webhook_inbox_firm_id_provider_provider_event_id_key UNIQUE (firm_id, provider, provider_event_id);


--
-- Name: payment_webhook_inbox payment_webhook_inbox_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_webhook_inbox
    ADD CONSTRAINT payment_webhook_inbox_pkey PRIMARY KEY (id);


--
-- Name: permissions permissions_key_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.permissions
    ADD CONSTRAINT permissions_key_unique UNIQUE (key);


--
-- Name: permissions permissions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.permissions
    ADD CONSTRAINT permissions_pkey PRIMARY KEY (id);


--
-- Name: portal_accesses portal_accesses_firm_id_contact_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses
    ADD CONSTRAINT portal_accesses_firm_id_contact_id_unique UNIQUE (firm_id, contact_id);


--
-- Name: portal_accesses portal_accesses_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses
    ADD CONSTRAINT portal_accesses_pkey PRIMARY KEY (id);


--
-- Name: portal_audit_logs portal_audit_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_audit_logs
    ADD CONSTRAINT portal_audit_logs_pkey PRIMARY KEY (id);


--
-- Name: portal_login_tokens portal_login_tokens_magic_token_hash_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_login_tokens
    ADD CONSTRAINT portal_login_tokens_magic_token_hash_unique UNIQUE (magic_token_hash);


--
-- Name: portal_login_tokens portal_login_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_login_tokens
    ADD CONSTRAINT portal_login_tokens_pkey PRIMARY KEY (id);


--
-- Name: portal_sessions portal_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_sessions
    ADD CONSTRAINT portal_sessions_pkey PRIMARY KEY (id);


--
-- Name: portal_sessions portal_sessions_token_hash_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_sessions
    ADD CONSTRAINT portal_sessions_token_hash_unique UNIQUE (token_hash);


--
-- Name: process_monitors process_monitors_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: process_monitors process_monitors_firm_id_legal_case_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_firm_id_legal_case_id_key UNIQUE (firm_id, legal_case_id);


--
-- Name: process_monitors process_monitors_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_pkey PRIMARY KEY (id);


--
-- Name: process_movements process_movements_firm_id_source_source_movement_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_firm_id_source_source_movement_id_key UNIQUE (firm_id, source, source_movement_id);


--
-- Name: process_movements process_movements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_pkey PRIMARY KEY (id);


--
-- Name: profile_permission profile_permission_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profile_permission
    ADD CONSTRAINT profile_permission_pkey PRIMARY KEY (id);


--
-- Name: profile_permission profile_permission_profile_id_permission_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profile_permission
    ADD CONSTRAINT profile_permission_profile_id_permission_id_unique UNIQUE (profile_id, permission_id);


--
-- Name: profiles profiles_id_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profiles
    ADD CONSTRAINT profiles_id_name_key UNIQUE (id, name);


--
-- Name: profiles profiles_name_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profiles
    ADD CONSTRAINT profiles_name_unique UNIQUE (name);


--
-- Name: profiles profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profiles
    ADD CONSTRAINT profiles_pkey PRIMARY KEY (id);


--
-- Name: proposal_templates proposal_templates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposal_templates
    ADD CONSTRAINT proposal_templates_pkey PRIMARY KEY (id);


--
-- Name: proposals proposals_firm_id_opportunity_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_firm_id_opportunity_id_id_key UNIQUE (firm_id, opportunity_id, id);


--
-- Name: proposals proposals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_pkey PRIMARY KEY (id);


--
-- Name: publication_deadlines publication_deadlines_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_pkey PRIMARY KEY (id);


--
-- Name: publication_deadlines publication_deadlines_publication_id_deadline_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_publication_id_deadline_id_unique UNIQUE (publication_id, deadline_id);


--
-- Name: publication_import_runs publication_import_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_import_runs
    ADD CONSTRAINT publication_import_runs_pkey PRIMARY KEY (id);


--
-- Name: publication_reviews publication_reviews_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews
    ADD CONSTRAINT publication_reviews_pkey PRIMARY KEY (id);


--
-- Name: publication_revisions publication_revisions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_revisions
    ADD CONSTRAINT publication_revisions_pkey PRIMARY KEY (id);


--
-- Name: publications publications_firm_id_source_source_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_firm_id_source_source_id_unique UNIQUE (firm_id, source, source_id);


--
-- Name: publications publications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_pkey PRIMARY KEY (id);


--
-- Name: rag_chunks rag_chunks_firm_id_source_type_source_id_chunk_index_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rag_chunks
    ADD CONSTRAINT rag_chunks_firm_id_source_type_source_id_chunk_index_key UNIQUE (firm_id, source_type, source_id, chunk_index);


--
-- Name: rag_chunks rag_chunks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rag_chunks
    ADD CONSTRAINT rag_chunks_pkey PRIMARY KEY (id);


--
-- Name: rate_bands rate_bands_firm_id_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_bands
    ADD CONSTRAINT rate_bands_firm_id_code_key UNIQUE (firm_id, code);


--
-- Name: rate_bands rate_bands_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_bands
    ADD CONSTRAINT rate_bands_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: rate_bands rate_bands_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_bands
    ADD CONSTRAINT rate_bands_pkey PRIMARY KEY (id);


--
-- Name: sealed_case_views sealed_case_views_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sealed_case_views
    ADD CONSTRAINT sealed_case_views_pkey PRIMARY KEY (id);


--
-- Name: seccional_fee_minimums seccional_fee_minimums_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.seccional_fee_minimums
    ADD CONSTRAINT seccional_fee_minimums_pkey PRIMARY KEY (id);


--
-- Name: security_incident_events security_incident_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incident_events
    ADD CONSTRAINT security_incident_events_pkey PRIMARY KEY (id);


--
-- Name: security_incidents security_incidents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incidents
    ADD CONSTRAINT security_incidents_pkey PRIMARY KEY (id);


--
-- Name: sessions sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);


--
-- Name: signature_events signature_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_events
    ADD CONSTRAINT signature_events_pkey PRIMARY KEY (id);


--
-- Name: signature_requests signature_requests_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: signature_requests signature_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_pkey PRIMARY KEY (id);


--
-- Name: signature_signers signature_signers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers
    ADD CONSTRAINT signature_signers_pkey PRIMARY KEY (id);


--
-- Name: signature_signers signature_signers_request_id_position_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers
    ADD CONSTRAINT signature_signers_request_id_position_key UNIQUE (request_id, "position");


--
-- Name: sod_overrides sod_overrides_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sod_overrides
    ADD CONSTRAINT sod_overrides_pkey PRIMARY KEY (id);


--
-- Name: stagnation_alerts stagnation_alerts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts
    ADD CONSTRAINT stagnation_alerts_pkey PRIMARY KEY (id);


--
-- Name: stagnation_rules stagnation_rules_firm_id_practice_area_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_rules
    ADD CONSTRAINT stagnation_rules_firm_id_practice_area_unique UNIQUE (firm_id, practice_area);


--
-- Name: stagnation_rules stagnation_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_rules
    ADD CONSTRAINT stagnation_rules_pkey PRIMARY KEY (id);


--
-- Name: sucumbencia_split_agreements sucumbencia_split_agreements_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements
    ADD CONSTRAINT sucumbencia_split_agreements_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: sucumbencia_split_agreements sucumbencia_split_agreements_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements
    ADD CONSTRAINT sucumbencia_split_agreements_pkey PRIMARY KEY (id);


--
-- Name: tasks tasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_pkey PRIMARY KEY (id);


--
-- Name: tax_period_confirmations tax_period_confirmations_firm_id_period_month_sequence_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_period_confirmations
    ADD CONSTRAINT tax_period_confirmations_firm_id_period_month_sequence_key UNIQUE (firm_id, period_month, sequence);


--
-- Name: tax_period_confirmations tax_period_confirmations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_period_confirmations
    ADD CONSTRAINT tax_period_confirmations_pkey PRIMARY KEY (id);


--
-- Name: time_entries time_entries_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: time_entries time_entries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_pkey PRIMARY KEY (id);


--
-- Name: user_two_factor user_two_factor_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_two_factor
    ADD CONSTRAINT user_two_factor_pkey PRIMARY KEY (id);


--
-- Name: user_two_factor user_two_factor_user_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_two_factor
    ADD CONSTRAINT user_two_factor_user_id_key UNIQUE (user_id);


--
-- Name: users users_email_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_email_unique UNIQUE (email);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: vault_access_logs vault_access_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_access_logs
    ADD CONSTRAINT vault_access_logs_pkey PRIMARY KEY (id);


--
-- Name: vault_disposal_request_items vault_disposal_request_items_firm_id_disposal_request_id_do_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_request_items
    ADD CONSTRAINT vault_disposal_request_items_firm_id_disposal_request_id_do_key UNIQUE (firm_id, disposal_request_id, document_id);


--
-- Name: vault_disposal_request_items vault_disposal_request_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_request_items
    ADD CONSTRAINT vault_disposal_request_items_pkey PRIMARY KEY (id);


--
-- Name: vault_disposal_requests vault_disposal_requests_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests
    ADD CONSTRAINT vault_disposal_requests_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: vault_disposal_requests vault_disposal_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests
    ADD CONSTRAINT vault_disposal_requests_pkey PRIMARY KEY (id);


--
-- Name: vault_disposal_terms vault_disposal_terms_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_terms
    ADD CONSTRAINT vault_disposal_terms_pkey PRIMARY KEY (id);


--
-- Name: vault_document_lifecycle_logs vault_document_lifecycle_logs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_lifecycle_logs
    ADD CONSTRAINT vault_document_lifecycle_logs_pkey PRIMARY KEY (id);


--
-- Name: vault_document_versions vault_document_versions_firm_id_document_id_version_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions
    ADD CONSTRAINT vault_document_versions_firm_id_document_id_version_number_key UNIQUE (firm_id, document_id, version_number);


--
-- Name: vault_document_versions vault_document_versions_firm_id_storage_path_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions
    ADD CONSTRAINT vault_document_versions_firm_id_storage_path_key UNIQUE (firm_id, storage_path);


--
-- Name: vault_document_versions vault_document_versions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions
    ADD CONSTRAINT vault_document_versions_pkey PRIMARY KEY (id);


--
-- Name: vault_documents vault_documents_firm_id_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_id_key UNIQUE (firm_id, id);


--
-- Name: vault_documents vault_documents_firm_id_source_filing_proof_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_source_filing_proof_id_key UNIQUE (firm_id, source_filing_proof_id);


--
-- Name: vault_documents vault_documents_firm_id_storage_path_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_storage_path_key UNIQUE (firm_id, storage_path);


--
-- Name: vault_documents vault_documents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_pkey PRIMARY KEY (id);


--
-- Name: vault_retention_policies vault_retention_policies_firm_id_document_kind_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_retention_policies
    ADD CONSTRAINT vault_retention_policies_firm_id_document_kind_key UNIQUE (firm_id, document_kind);


--
-- Name: vault_retention_policies vault_retention_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_retention_policies
    ADD CONSTRAINT vault_retention_policies_pkey PRIMARY KEY (id);


--
-- Name: whatsapp_connections whatsapp_connections_firm_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_firm_id_unique UNIQUE (firm_id);


--
-- Name: whatsapp_connections whatsapp_connections_phone_number_id_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_phone_number_id_unique UNIQUE (phone_number_id);


--
-- Name: whatsapp_connections whatsapp_connections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_pkey PRIMARY KEY (id);


--
-- Name: whatsapp_hourly_turn_caps whatsapp_hourly_turn_caps_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_hourly_turn_caps
    ADD CONSTRAINT whatsapp_hourly_turn_caps_pkey PRIMARY KEY (firm_id, phone_hash, bucket_start);


--
-- Name: whatsapp_messages whatsapp_messages_firm_id_wamid_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_firm_id_wamid_unique UNIQUE (firm_id, wamid);


--
-- Name: whatsapp_messages whatsapp_messages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_pkey PRIMARY KEY (id);


--
-- Name: whatsapp_threads whatsapp_threads_firm_id_phone_hash_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_threads
    ADD CONSTRAINT whatsapp_threads_firm_id_phone_hash_unique UNIQUE (firm_id, phone_hash);


--
-- Name: whatsapp_threads whatsapp_threads_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_threads
    ADD CONSTRAINT whatsapp_threads_pkey PRIMARY KEY (id);


--
-- Name: whatsapp_webhook_events whatsapp_webhook_events_firm_id_wamid_unique; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_webhook_events
    ADD CONSTRAINT whatsapp_webhook_events_firm_id_wamid_unique UNIQUE (firm_id, wamid);


--
-- Name: whatsapp_webhook_events whatsapp_webhook_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_webhook_events
    ADD CONSTRAINT whatsapp_webhook_events_pkey PRIMARY KEY (id);


--
-- Name: activity_log_action_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX activity_log_action_index ON public.activity_log USING btree (action);


--
-- Name: activity_log_firm_id_created_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX activity_log_firm_id_created_at_index ON public.activity_log USING btree (firm_id, created_at);


--
-- Name: agent_messages_firm_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_messages_firm_created_at ON public.agent_messages USING btree (firm_id, created_at) INCLUDE (total_tokens);


--
-- Name: agent_messages_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_messages_run ON public.agent_messages USING btree (firm_id, run_id, id);


--
-- Name: agent_plan_revisions_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_plan_revisions_run ON public.agent_plan_revisions USING btree (firm_id, run_id, id);


--
-- Name: agent_proposals_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_proposals_run ON public.agent_proposals USING btree (firm_id, run_id, id);


--
-- Name: agent_proposals_run_kind_hash_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX agent_proposals_run_kind_hash_unique ON public.agent_proposals USING btree (firm_id, run_id, kind, payload_hash) WHERE (payload_hash IS NOT NULL);


--
-- Name: agent_proposals_session_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_proposals_session_status ON public.agent_proposals USING btree (firm_id, session_id, status, id DESC);


--
-- Name: agent_run_attachments_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_run_attachments_run ON public.agent_run_attachments USING btree (firm_id, run_id, id);


--
-- Name: agent_runs_session_recent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_runs_session_recent ON public.agent_runs USING btree (firm_id, session_id, id DESC);


--
-- Name: agent_sessions_firm_user_recent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_sessions_firm_user_recent ON public.agent_sessions USING btree (firm_id, user_id, updated_at DESC, id DESC);


--
-- Name: agent_subtasks_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_subtasks_run ON public.agent_subtasks USING btree (firm_id, run_id, id);


--
-- Name: agent_tool_call_cases_case_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_tool_call_cases_case_run ON public.agent_tool_call_cases USING btree (firm_id, legal_case_id, run_id);


--
-- Name: agent_tool_call_sources_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_tool_call_sources_lookup ON public.agent_tool_call_sources USING btree (firm_id, source_type, source_id, run_id);


--
-- Name: agent_tool_calls_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX agent_tool_calls_run ON public.agent_tool_calls USING btree (firm_id, run_id, id);


--
-- Name: ai_usage_events_firm_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX ai_usage_events_firm_created_at ON public.ai_usage_events USING btree (firm_id, created_at) INCLUDE (total_tokens);


--
-- Name: appointments_firm_id_area_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX appointments_firm_id_area_index ON public.appointments USING btree (firm_id, area);


--
-- Name: appointments_firm_id_starts_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX appointments_firm_id_starts_at_index ON public.appointments USING btree (firm_id, starts_at);


--
-- Name: bank_reconciliation_active_entry_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX bank_reconciliation_active_entry_unique ON public.bank_reconciliation_matches USING btree (firm_id, entry_id) WHERE (unmatched_at IS NULL);


--
-- Name: bank_reconciliation_active_line_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX bank_reconciliation_active_line_unique ON public.bank_reconciliation_matches USING btree (firm_id, line_id) WHERE (unmatched_at IS NULL);


--
-- Name: bank_reconciliation_history; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX bank_reconciliation_history ON public.bank_reconciliation_matches USING btree (firm_id, line_id, matched_at);


--
-- Name: bank_statement_imports_account_period; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX bank_statement_imports_account_period ON public.bank_statement_imports USING btree (firm_id, account_id, period_from, period_to);


--
-- Name: bank_statement_lines_pending; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX bank_statement_lines_pending ON public.bank_statement_lines USING btree (firm_id, account_id, posted_on, id) WHERE (status = 'pendente'::text);


--
-- Name: break_glass_requests_lookup_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX break_glass_requests_lookup_idx ON public.break_glass_requests USING btree (firm_id, legal_case_id, requester_user_id, status);


--
-- Name: break_glass_requests_one_open_per_user_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX break_glass_requests_one_open_per_user_idx ON public.break_glass_requests USING btree (firm_id, legal_case_id, requester_user_id) WHERE ((status)::text = ANY ((ARRAY['pending'::character varying, 'approved'::character varying])::text[]));


--
-- Name: cache_expiration_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cache_expiration_index ON public.cache USING btree (expiration);


--
-- Name: cache_locks_expiration_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX cache_locks_expiration_index ON public.cache_locks USING btree (expiration);


--
-- Name: caderno_runs_firm_id_caderno_date_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX caderno_runs_firm_id_caderno_date_index ON public.caderno_runs USING btree (firm_id, caderno_date);


--
-- Name: calendar_entries_court_id_starts_on_ends_on_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX calendar_entries_court_id_starts_on_ends_on_index ON public.calendar_entries USING btree (court_id, starts_on, ends_on);


--
-- Name: calendar_entries_firm_id_is_current_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX calendar_entries_firm_id_is_current_index ON public.calendar_entries USING btree (firm_id, is_current);


--
-- Name: calendar_entries_import_source_import_external_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX calendar_entries_import_source_import_external_id_index ON public.calendar_entries USING btree (import_source, import_external_id);


--
-- Name: calendar_entries_is_current_status_starts_on_ends_on_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX calendar_entries_is_current_status_starts_on_ends_on_index ON public.calendar_entries USING btree (is_current, status, starts_on, ends_on);


--
-- Name: case_expense_opponent_expense; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_opponent_expense ON public.case_expense_opponent_reimbursements USING btree (firm_id, expense_id);


--
-- Name: case_expense_payment_links_expense; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_payment_links_expense ON public.case_expense_payment_links USING btree (firm_id, expense_id, entry_id);


--
-- Name: case_expense_receipt_deletion_outbox_pending; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_receipt_deletion_outbox_pending ON public.case_expense_receipt_deletion_outbox USING btree (available_at, id);


--
-- Name: case_expense_receipts_expense; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_receipts_expense ON public.case_expense_receipts USING btree (firm_id, expense_id, id);


--
-- Name: case_expense_settlement_allocations_expense; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_settlement_allocations_expense ON public.case_expense_settlement_allocations USING btree (firm_id, expense_id, source, settlement_id);


--
-- Name: case_expense_title_links_active_expense; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX case_expense_title_links_active_expense ON public.case_expense_title_links USING btree (firm_id, expense_id) WHERE active;


--
-- Name: case_expense_title_links_title; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expense_title_links_title ON public.case_expense_title_links USING btree (firm_id, title_id);


--
-- Name: case_expenses_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expenses_case ON public.case_expenses USING btree (firm_id, legal_case_id, incurred_on DESC, id DESC);


--
-- Name: case_expenses_client_fund_statement; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expenses_client_fund_statement ON public.case_expenses USING btree (firm_id, client_fund_statement_id) WHERE (client_fund_statement_id IS NOT NULL);


--
-- Name: case_expenses_invoice; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expenses_invoice ON public.case_expenses USING btree (firm_id, invoice_id) WHERE (invoice_id IS NOT NULL);


--
-- Name: case_expenses_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_expenses_status ON public.case_expenses USING btree (firm_id, status, incurred_on DESC, id DESC);


--
-- Name: case_fee_agreements_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_fee_agreements_case ON public.case_fee_agreements USING btree (firm_id, legal_case_id, version DESC, id DESC);


--
-- Name: case_fee_event_titles_event; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_fee_event_titles_event ON public.case_fee_event_titles USING btree (firm_id, event_id, id);


--
-- Name: case_fee_events_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_fee_events_case ON public.case_fee_events USING btree (firm_id, legal_case_id, recognition_on, id);


--
-- Name: case_members_firm_id_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX case_members_firm_id_user_id_index ON public.case_members USING btree (firm_id, user_id);


--
-- Name: channel_capture_entries_firm_id_assigned_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX channel_capture_entries_firm_id_assigned_user_id_index ON public.channel_capture_entries USING btree (firm_id, assigned_user_id);


--
-- Name: channel_capture_entries_firm_id_captured_at_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX channel_capture_entries_firm_id_captured_at_id_index ON public.channel_capture_entries USING btree (firm_id, captured_at, id);


--
-- Name: channel_capture_entries_firm_id_channel_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX channel_capture_entries_firm_id_channel_status_index ON public.channel_capture_entries USING btree (firm_id, channel, status);


--
-- Name: channel_capture_entries_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX channel_capture_entries_firm_id_contact_id_index ON public.channel_capture_entries USING btree (firm_id, contact_id);


--
-- Name: client_fund_item_receipt_payout_entry; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX client_fund_item_receipt_payout_entry ON public.client_fund_statement_items USING btree (firm_id, payout_entry_id) WHERE (payout_entry_id IS NOT NULL);


--
-- Name: client_fund_receipts_client; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX client_fund_receipts_client ON public.client_fund_receipts USING btree (firm_id, contact_id, cleared_on, id);


--
-- Name: client_fund_statement_receipt_once; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX client_fund_statement_receipt_once ON public.client_fund_statement_items USING btree (firm_id, statement_id, receipt_id);


--
-- Name: collection_reminders_active_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX collection_reminders_active_unique ON public.collection_reminders USING btree (firm_id, title_id, offset_days, channel) WHERE active;


--
-- Name: collection_reminders_due; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX collection_reminders_due ON public.collection_reminders USING btree (scheduled_at, id);


--
-- Name: confidential_access_logs_case_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX confidential_access_logs_case_idx ON public.confidential_access_logs USING btree (firm_id, legal_case_id, accessed_at DESC);


--
-- Name: confidential_access_logs_resource_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX confidential_access_logs_resource_idx ON public.confidential_access_logs USING btree (firm_id, resource_type, resource_id, accessed_at DESC);


--
-- Name: conflict_clearances_matter; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX conflict_clearances_matter ON public.conflict_clearances USING btree (firm_id, opportunity_id);


--
-- Name: connector_audit_logs_firm_recent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX connector_audit_logs_firm_recent ON public.connector_audit_logs USING btree (firm_id, id DESC);


--
-- Name: connector_oauth_states_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX connector_oauth_states_lookup ON public.connector_oauth_states USING btree (firm_id, user_id, expires_at);


--
-- Name: contact_interactions_opportunity; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX contact_interactions_opportunity ON public.contact_interactions USING btree (firm_id, contact_id, opportunity_id) WHERE (opportunity_id IS NOT NULL);


--
-- Name: contact_interactions_timeline; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX contact_interactions_timeline ON public.contact_interactions USING btree (firm_id, contact_id, occurred_at DESC, id DESC);


--
-- Name: contacts_conflict_screening; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX contacts_conflict_screening ON public.contacts USING btree (firm_id, id);


--
-- Name: contacts_firm_id_contact_type_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX contacts_firm_id_contact_type_index ON public.contacts USING btree (firm_id, contact_type);


--
-- Name: contacts_firm_recent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX contacts_firm_recent ON public.contacts USING btree (firm_id, created_at DESC, id DESC);


--
-- Name: court_credentials_firm_id_legal_case_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX court_credentials_firm_id_legal_case_id_index ON public.court_credentials USING btree (firm_id, legal_case_id);


--
-- Name: court_units_court_id_external_code_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX court_units_court_id_external_code_index ON public.court_units USING btree (court_id, external_code);


--
-- Name: crm_conflict_records_firm_purge; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX crm_conflict_records_firm_purge ON public.crm_conflict_records USING btree (firm_id, kind, purge_on, id);


--
-- Name: data_subject_request_events_firm_request_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX data_subject_request_events_firm_request_idx ON public.data_subject_request_events USING btree (firm_id, request_id, id);


--
-- Name: data_subject_requests_firm_contact_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX data_subject_requests_firm_contact_idx ON public.data_subject_requests USING btree (firm_id, contact_id);


--
-- Name: data_subject_requests_firm_created_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX data_subject_requests_firm_created_idx ON public.data_subject_requests USING btree (firm_id, created_at DESC);


--
-- Name: data_subject_requests_firm_status_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX data_subject_requests_firm_status_due_idx ON public.data_subject_requests USING btree (firm_id, status, due_on);


--
-- Name: deadline_reviews_deadline_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX deadline_reviews_deadline_id_status_index ON public.deadline_reviews USING btree (deadline_id, status);


--
-- Name: deadline_reviews_firm_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX deadline_reviews_firm_id_status_index ON public.deadline_reviews USING btree (firm_id, status);


--
-- Name: deadlines_firm_id_fatal_deadline_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX deadlines_firm_id_fatal_deadline_index ON public.deadlines USING btree (firm_id, fatal_deadline);


--
-- Name: deadlines_firm_id_workflow_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX deadlines_firm_id_workflow_status_index ON public.deadlines USING btree (firm_id, workflow_status);


--
-- Name: document_generations_contact_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_generations_contact_idx ON public.document_generations USING btree (firm_id, contact_id);


--
-- Name: document_generations_vault_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_generations_vault_idx ON public.document_generations USING btree (firm_id, vault_document_id);


--
-- Name: document_obligation_events_obligation_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_obligation_events_obligation_idx ON public.document_obligation_events USING btree (firm_id, obligation_id, id);


--
-- Name: document_obligations_case_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_obligations_case_idx ON public.document_obligations USING btree (firm_id, legal_case_id);


--
-- Name: document_obligations_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_obligations_due_idx ON public.document_obligations USING btree (firm_id, status, due_on);


--
-- Name: document_obligations_responsible_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_obligations_responsible_idx ON public.document_obligations USING btree (firm_id, responsible_user_id, status);


--
-- Name: document_requirements_firm_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_requirements_firm_case ON public.document_requirements USING btree (firm_id, legal_case_id, id);


--
-- Name: document_requirements_firm_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_requirements_firm_contact ON public.document_requirements USING btree (firm_id, contact_id);


--
-- Name: document_validation_results_req; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX document_validation_results_req ON public.document_validation_results USING btree (firm_id, requirement_id, id DESC);


--
-- Name: domicilio_clients_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_clients_contact ON public.domicilio_clients USING btree (firm_id, contact_id, cnpj);


--
-- Name: domicilio_clients_firm_id_monitoring_enabled_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_clients_firm_id_monitoring_enabled_index ON public.domicilio_clients USING btree (firm_id, monitoring_enabled);


--
-- Name: domicilio_communications_firm_id_case_number_index_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_communications_firm_id_case_number_index_index ON public.domicilio_communications USING btree (firm_id, case_number_index);


--
-- Name: domicilio_communications_firm_id_legal_case_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_communications_firm_id_legal_case_id_index ON public.domicilio_communications USING btree (firm_id, legal_case_id);


--
-- Name: domicilio_communications_firm_id_outcome_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_communications_firm_id_outcome_index ON public.domicilio_communications USING btree (firm_id, outcome);


--
-- Name: domicilio_openings_firm_id_domicilio_communication_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX domicilio_openings_firm_id_domicilio_communication_id_index ON public.domicilio_openings USING btree (firm_id, domicilio_communication_id);


--
-- Name: expert_examinations_firm_id_examination_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX expert_examinations_firm_id_examination_at_index ON public.expert_examinations USING btree (firm_id, examination_at);


--
-- Name: expert_examinations_firm_id_legal_case_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX expert_examinations_firm_id_legal_case_id_index ON public.expert_examinations USING btree (firm_id, legal_case_id);


--
-- Name: expert_examinations_firm_id_report_due_on_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX expert_examinations_firm_id_report_due_on_index ON public.expert_examinations USING btree (firm_id, report_due_on);


--
-- Name: export_logs_user_recent_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX export_logs_user_recent_idx ON public.export_logs USING btree (firm_id, user_id, created_at DESC);


--
-- Name: failed_jobs_connection_queue_failed_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX failed_jobs_connection_queue_failed_at_index ON public.failed_jobs USING btree (connection, queue, failed_at);


--
-- Name: filing_proofs_firm_id_deadline_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX filing_proofs_firm_id_deadline_id_index ON public.filing_proofs USING btree (firm_id, deadline_id);


--
-- Name: filing_proofs_firm_id_id_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX filing_proofs_firm_id_id_unique ON public.filing_proofs USING btree (firm_id, id);


--
-- Name: finance_accounts_firm_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_accounts_firm_active ON public.finance_accounts USING btree (firm_id, active, name);


--
-- Name: finance_budget_lines_report; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_budget_lines_report ON public.finance_budget_lines USING btree (firm_id, budget_id, month, category_id);


--
-- Name: finance_categories_firm_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_categories_firm_active ON public.finance_categories USING btree (firm_id, active, name);


--
-- Name: finance_charges_one_active_per_title; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX finance_charges_one_active_per_title ON public.finance_charges USING btree (firm_id, title_id) WHERE (status = ANY (ARRAY['criando'::text, 'aguardando_dados'::text, 'pendente'::text, 'confirmado'::text, 'cancelamento_pendente'::text, 'requer_conciliacao'::text, 'erro'::text]));


--
-- Name: finance_entries_account_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_entries_account_date ON public.finance_entries USING btree (firm_id, account_id, occurred_on);


--
-- Name: finance_entries_category_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_entries_category_date ON public.finance_entries USING btree (firm_id, category_id, occurred_on);


--
-- Name: finance_entries_firm_occurred; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_entries_firm_occurred ON public.finance_entries USING btree (firm_id, occurred_on, id);


--
-- Name: finance_entries_reversal_original_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX finance_entries_reversal_original_unique ON public.finance_entries USING btree (firm_id, reverses_entry_id) WHERE (reverses_entry_id IS NOT NULL);


--
-- Name: finance_entries_transfer_leg_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX finance_entries_transfer_leg_unique ON public.finance_entries USING btree (firm_id, transfer_group_id, direction) WHERE (transfer_group_id IS NOT NULL);


--
-- Name: finance_entry_links_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_entry_links_case ON public.finance_entry_links USING btree (firm_id, legal_case_id) WHERE (legal_case_id IS NOT NULL);


--
-- Name: finance_entry_links_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_entry_links_contact ON public.finance_entry_links USING btree (firm_id, contact_id) WHERE (contact_id IS NOT NULL);


--
-- Name: finance_title_links_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_title_links_case ON public.finance_title_links USING btree (firm_id, legal_case_id) WHERE (legal_case_id IS NOT NULL);


--
-- Name: finance_title_links_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_title_links_contact ON public.finance_title_links USING btree (firm_id, contact_id) WHERE (contact_id IS NOT NULL);


--
-- Name: finance_title_settlements_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_title_settlements_active ON public.finance_title_settlements USING btree (firm_id, title_id) WHERE (reversed_by_entry_id IS NULL);


--
-- Name: finance_titles_firm_due; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX finance_titles_firm_due ON public.finance_titles USING btree (firm_id, kind, due_on, status);


--
-- Name: firm_memories_firm_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX firm_memories_firm_case ON public.firm_memories USING btree (firm_id, legal_case_id) WHERE (legal_case_id IS NOT NULL);


--
-- Name: firm_memories_firm_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX firm_memories_firm_status ON public.firm_memories USING btree (firm_id, status, scope, id DESC);


--
-- Name: firm_user_invite_token_hash_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX firm_user_invite_token_hash_unique ON public.firm_user USING btree (invite_token_hash) WHERE (invite_token_hash IS NOT NULL);


--
-- Name: firm_user_supervisor; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX firm_user_supervisor ON public.firm_user USING btree (firm_id, supervisor_membership_id) WHERE (supervisor_membership_id IS NOT NULL);


--
-- Name: follow_ups_by_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX follow_ups_by_contact ON public.follow_ups USING btree (firm_id, contact_id);


--
-- Name: follow_ups_by_responsible; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX follow_ups_by_responsible ON public.follow_ups USING btree (firm_id, responsible_member_id) WHERE (responsible_member_id IS NOT NULL);


--
-- Name: follow_ups_open_by_due_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX follow_ups_open_by_due_date ON public.follow_ups USING btree (firm_id, due_on) WHERE ((status)::text = ANY ((ARRAY['pending'::character varying, 'due'::character varying])::text[]));


--
-- Name: funnel_stages_one_terminal_per_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX funnel_stages_one_terminal_per_kind ON public.funnel_stages USING btree (firm_id, kind) WHERE ((kind)::text = ANY ((ARRAY['won'::character varying, 'lost'::character varying])::text[]));


--
-- Name: funnel_stages_unique_name; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX funnel_stages_unique_name ON public.funnel_stages USING btree (firm_id, public.funnel_stage_name_key((name)::text));


--
-- Name: hearings_firm_id_legal_case_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX hearings_firm_id_legal_case_id_index ON public.hearings USING btree (firm_id, legal_case_id);


--
-- Name: hearings_firm_id_starts_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX hearings_firm_id_starts_at_index ON public.hearings USING btree (firm_id, starts_at);


--
-- Name: in_app_notifications_user_unread_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX in_app_notifications_user_unread_idx ON public.in_app_notifications USING btree (firm_id, user_id, read_at, created_at DESC);


--
-- Name: intake_checklist_items_required_pending; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX intake_checklist_items_required_pending ON public.intake_checklist_items USING btree (firm_id, checklist_id) WHERE (required AND ((status)::text = 'pendente'::text));


--
-- Name: intake_checklists_by_contact; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX intake_checklists_by_contact ON public.intake_checklists USING btree (firm_id, contact_id, id);


--
-- Name: intake_checklists_by_opportunity; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX intake_checklists_by_opportunity ON public.intake_checklists USING btree (firm_id, opportunity_id, id);


--
-- Name: invoice_items_reserved_time; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX invoice_items_reserved_time ON public.invoice_items USING btree (firm_id, time_entry_id) WHERE (reservation_active AND (time_entry_id IS NOT NULL));


--
-- Name: invoices_firm_month; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX invoices_firm_month ON public.invoices USING btree (firm_id, competence_month, status, client_contact_id);


--
-- Name: jobs_queue_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX jobs_queue_id_index ON public.jobs USING btree (queue, id);


--
-- Name: legal_cases_conflict_screening; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_conflict_screening ON public.legal_cases USING btree (firm_id, id);


--
-- Name: legal_cases_firm_id_case_number_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_firm_id_case_number_index ON public.legal_cases USING btree (firm_id, case_number);


--
-- Name: legal_cases_firm_id_case_number_index_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_firm_id_case_number_index_index ON public.legal_cases USING btree (firm_id, case_number_index);


--
-- Name: legal_cases_firm_id_responsible_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_firm_id_responsible_user_id_index ON public.legal_cases USING btree (firm_id, responsible_user_id);


--
-- Name: legal_cases_firm_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_firm_id_status_index ON public.legal_cases USING btree (firm_id, status);


--
-- Name: legal_cases_outcome_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX legal_cases_outcome_idx ON public.legal_cases USING btree (firm_id, outcome_at) WHERE (outcome IS NOT NULL);


--
-- Name: member_oab_registrations_firm_id_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX member_oab_registrations_firm_id_user_id_index ON public.member_oab_registrations USING btree (firm_id, user_id);


--
-- Name: opportunities_assistant; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX opportunities_assistant ON public.opportunities USING btree (firm_id, assistant_membership_id) WHERE (assistant_membership_id IS NOT NULL);


--
-- Name: opportunities_responsible_member; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX opportunities_responsible_member ON public.opportunities USING btree (firm_id, responsible_member_id) WHERE (responsible_member_id IS NOT NULL);


--
-- Name: opportunities_stage; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX opportunities_stage ON public.opportunities USING btree (firm_id, stage_id);


--
-- Name: opportunity_opposing_parties_matter; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX opportunity_opposing_parties_matter ON public.opportunity_opposing_parties USING btree (firm_id, opportunity_id, id);


--
-- Name: opportunity_opposing_parties_screening; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX opportunity_opposing_parties_screening ON public.opportunity_opposing_parties USING btree (firm_id, id);


--
-- Name: payment_secret_reveals_expiry; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_secret_reveals_expiry ON public.payment_secret_reveals USING btree (expires_at);


--
-- Name: payment_webhook_inbox_claimable; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_webhook_inbox_claimable ON public.payment_webhook_inbox USING btree (status, next_attempt_at, processing_lease_until, received_at, id);


--
-- Name: payment_webhook_inbox_pending; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX payment_webhook_inbox_pending ON public.payment_webhook_inbox USING btree (status, received_at, id) WHERE (status = 'pendente'::text);


--
-- Name: portal_audit_logs_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_audit_logs_firm_id_contact_id_index ON public.portal_audit_logs USING btree (firm_id, contact_id);


--
-- Name: portal_audit_logs_firm_id_created_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_audit_logs_firm_id_created_at_index ON public.portal_audit_logs USING btree (firm_id, created_at);


--
-- Name: portal_login_tokens_expires_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_login_tokens_expires_at_index ON public.portal_login_tokens USING btree (expires_at);


--
-- Name: portal_login_tokens_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_login_tokens_firm_id_contact_id_index ON public.portal_login_tokens USING btree (firm_id, contact_id);


--
-- Name: portal_login_tokens_firm_id_email_hash_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_login_tokens_firm_id_email_hash_index ON public.portal_login_tokens USING btree (firm_id, email_hash);


--
-- Name: portal_sessions_expires_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_sessions_expires_at_index ON public.portal_sessions USING btree (expires_at);


--
-- Name: portal_sessions_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX portal_sessions_firm_id_contact_id_index ON public.portal_sessions USING btree (firm_id, contact_id);


--
-- Name: process_monitors_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX process_monitors_due_idx ON public.process_monitors USING btree (provider, active, last_checked_at);


--
-- Name: process_movements_monitor_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX process_movements_monitor_idx ON public.process_movements USING btree (firm_id, monitor_id, occurred_at DESC, id DESC);


--
-- Name: process_movements_new_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX process_movements_new_idx ON public.process_movements USING btree (firm_id, status) WHERE ((status)::text = 'nova'::text);


--
-- Name: proposal_templates_firm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX proposal_templates_firm ON public.proposal_templates USING btree (firm_id, id);


--
-- Name: proposals_series_version; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX proposals_series_version ON public.proposals USING btree (firm_id, opportunity_id, COALESCE(series_id, id), version);


--
-- Name: publication_deadlines_firm_id_deadline_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publication_deadlines_firm_id_deadline_id_index ON public.publication_deadlines USING btree (firm_id, deadline_id);


--
-- Name: publication_import_runs_firm_id_started_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publication_import_runs_firm_id_started_at_index ON public.publication_import_runs USING btree (firm_id, started_at);


--
-- Name: publication_reviews_deadline_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publication_reviews_deadline_id_status_index ON public.publication_reviews USING btree (deadline_id, status);


--
-- Name: publication_reviews_firm_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publication_reviews_firm_id_status_index ON public.publication_reviews USING btree (firm_id, status);


--
-- Name: publication_reviews_one_pending_per_deadline; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX publication_reviews_one_pending_per_deadline ON public.publication_reviews USING btree (deadline_id) WHERE ((status)::text = 'pending'::text);


--
-- Name: publication_revisions_firm_id_publication_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publication_revisions_firm_id_publication_id_index ON public.publication_revisions USING btree (firm_id, publication_id);


--
-- Name: publications_firm_id_case_number_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publications_firm_id_case_number_index ON public.publications USING btree (firm_id, case_number);


--
-- Name: publications_firm_id_legal_case_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publications_firm_id_legal_case_id_index ON public.publications USING btree (firm_id, legal_case_id);


--
-- Name: publications_firm_id_status_availability_date_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX publications_firm_id_status_availability_date_index ON public.publications USING btree (firm_id, status, availability_date);


--
-- Name: rag_chunks_embedding_hnsw; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rag_chunks_embedding_hnsw ON public.rag_chunks USING hnsw (embedding public.vector_cosine_ops);


--
-- Name: rag_chunks_firm_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rag_chunks_firm_case ON public.rag_chunks USING btree (firm_id, legal_case_id) WHERE (legal_case_id IS NOT NULL);


--
-- Name: rag_chunks_firm_source; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX rag_chunks_firm_source ON public.rag_chunks USING btree (firm_id, source_type, source_id);


--
-- Name: sealed_case_views_firm_id_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sealed_case_views_firm_id_user_id_index ON public.sealed_case_views USING btree (firm_id, user_id);


--
-- Name: sealed_case_views_legal_case_id_viewed_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sealed_case_views_legal_case_id_viewed_at_index ON public.sealed_case_views USING btree (legal_case_id, viewed_at);


--
-- Name: seccional_fee_minimums_firm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX seccional_fee_minimums_firm ON public.seccional_fee_minimums USING btree (firm_id, uf, id);


--
-- Name: security_incidents_firm_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX security_incidents_firm_status_idx ON public.security_incidents USING btree (firm_id, status, detected_at DESC);


--
-- Name: sessions_last_activity_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sessions_last_activity_index ON public.sessions USING btree (last_activity);


--
-- Name: sessions_user_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sessions_user_id_index ON public.sessions USING btree (user_id);


--
-- Name: signature_events_request_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX signature_events_request_idx ON public.signature_events USING btree (firm_id, request_id, id);


--
-- Name: signature_requests_closed_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX signature_requests_closed_idx ON public.signature_requests USING btree (closed_at) WHERE (closed_at IS NOT NULL);


--
-- Name: signature_requests_document_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX signature_requests_document_idx ON public.signature_requests USING btree (firm_id, vault_document_id);


--
-- Name: signature_requests_provider_ref_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX signature_requests_provider_ref_unique ON public.signature_requests USING btree (provider_ref) WHERE (provider_ref IS NOT NULL);


--
-- Name: signature_requests_status_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX signature_requests_status_idx ON public.signature_requests USING btree (firm_id, status, id);


--
-- Name: signature_signers_contact_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX signature_signers_contact_idx ON public.signature_signers USING btree (firm_id, contact_id);


--
-- Name: sod_overrides_active_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX sod_overrides_active_unique ON public.sod_overrides USING btree (firm_id, rule_key) WHERE (revoked_at IS NULL);


--
-- Name: stagnation_alerts_firm_id_responsible_user_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX stagnation_alerts_firm_id_responsible_user_id_status_index ON public.stagnation_alerts USING btree (firm_id, responsible_user_id, status);


--
-- Name: stagnation_alerts_firm_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX stagnation_alerts_firm_id_status_index ON public.stagnation_alerts USING btree (firm_id, status);


--
-- Name: stagnation_alerts_legal_case_id_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX stagnation_alerts_legal_case_id_status_index ON public.stagnation_alerts USING btree (legal_case_id, status);


--
-- Name: stagnation_alerts_one_open_per_case_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX stagnation_alerts_one_open_per_case_kind ON public.stagnation_alerts USING btree (legal_case_id, kind) WHERE ((status)::text = 'open'::text);


--
-- Name: stagnation_rules_firm_default_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX stagnation_rules_firm_default_unique ON public.stagnation_rules USING btree (firm_id) WHERE (practice_area IS NULL);


--
-- Name: sucumbencia_split_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX sucumbencia_split_active ON public.sucumbencia_split_agreements USING btree (firm_id, member_id, valid_from DESC, id DESC);


--
-- Name: tasks_collection_title_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX tasks_collection_title_unique ON public.tasks USING btree (firm_id, collection_title_id) WHERE (collection_title_id IS NOT NULL);


--
-- Name: tasks_firm_id_area_status_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX tasks_firm_id_area_status_index ON public.tasks USING btree (firm_id, area, status);


--
-- Name: tasks_firm_id_due_on_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX tasks_firm_id_due_on_index ON public.tasks USING btree (firm_id, due_on);


--
-- Name: tax_period_confirmations_month_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX tax_period_confirmations_month_idx ON public.tax_period_confirmations USING btree (firm_id, period_month, sequence DESC);


--
-- Name: time_entries_case_report; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX time_entries_case_report ON public.time_entries USING btree (firm_id, legal_case_id, worked_on, status);


--
-- Name: time_entries_member_week; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX time_entries_member_week ON public.time_entries USING btree (firm_id, membership_id, worked_on, id);


--
-- Name: vault_access_logs_document; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_access_logs_document ON public.vault_access_logs USING btree (firm_id, document_id, id);


--
-- Name: vault_document_lifecycle_logs_doc_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_document_lifecycle_logs_doc_idx ON public.vault_document_lifecycle_logs USING btree (firm_id, document_id, id DESC);


--
-- Name: vault_documents_case; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_documents_case ON public.vault_documents USING btree (firm_id, legal_case_id, id DESC) WHERE (deleted_at IS NULL);


--
-- Name: vault_documents_external_source_etag_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX vault_documents_external_source_etag_unique ON public.vault_documents USING btree (firm_id, external_connector, external_drive_id, external_item_id, external_etag, COALESCE(legal_case_id, (0)::bigint), COALESCE(contact_id, (0)::bigint)) WHERE ((deleted_at IS NULL) AND (external_connector IS NOT NULL));


--
-- Name: vault_documents_firm_recent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_documents_firm_recent ON public.vault_documents USING btree (firm_id, deleted_at, created_at DESC, id DESC);


--
-- Name: vault_documents_lifecycle_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_documents_lifecycle_idx ON public.vault_documents USING btree (firm_id, lifecycle_state, deleted_at, id DESC);


--
-- Name: vault_documents_retention_due_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX vault_documents_retention_due_idx ON public.vault_documents USING btree (firm_id, retention_ends_on) WHERE ((erased_at IS NULL) AND (retention_ends_on IS NOT NULL));


--
-- Name: whatsapp_messages_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_messages_firm_id_contact_id_index ON public.whatsapp_messages USING btree (firm_id, contact_id);


--
-- Name: whatsapp_messages_firm_id_thread_id_event_timestamp_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_messages_firm_id_thread_id_event_timestamp_index ON public.whatsapp_messages USING btree (firm_id, thread_id, event_timestamp);


--
-- Name: whatsapp_threads_firm_id_contact_id_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_threads_firm_id_contact_id_index ON public.whatsapp_threads USING btree (firm_id, contact_id);


--
-- Name: whatsapp_threads_firm_id_last_message_at_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_threads_firm_id_last_message_at_index ON public.whatsapp_threads USING btree (firm_id, last_message_at);


--
-- Name: whatsapp_webhook_events_firm_id_phone_hash_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_webhook_events_firm_id_phone_hash_index ON public.whatsapp_webhook_events USING btree (firm_id, phone_hash);


--
-- Name: whatsapp_webhook_events_firm_id_status_event_timestamp_index; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX whatsapp_webhook_events_firm_id_status_event_timestamp_index ON public.whatsapp_webhook_events USING btree (firm_id, status, event_timestamp);


--
-- Name: access_reviews access_reviews_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER access_reviews_append_only BEFORE DELETE OR UPDATE OR TRUNCATE ON public.access_reviews FOR EACH STATEMENT EXECUTE FUNCTION public.reject_access_review_mutation();


--
-- Name: agent_plan_revisions agent_plan_revisions_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_plan_revisions_append_only BEFORE DELETE OR UPDATE ON public.agent_plan_revisions FOR EACH ROW EXECUTE FUNCTION public.agent_plan_revisions_append_only();


--
-- Name: agent_plan_revisions agent_plan_revisions_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_plan_revisions_no_truncate BEFORE TRUNCATE ON public.agent_plan_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.agent_plan_revisions_append_only();


--
-- Name: agent_tool_call_cases agent_tool_call_cases_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_call_cases_append_only BEFORE DELETE OR UPDATE ON public.agent_tool_call_cases FOR EACH ROW EXECUTE FUNCTION public.agent_tool_call_cases_append_only();


--
-- Name: agent_tool_call_cases agent_tool_call_cases_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_call_cases_no_truncate BEFORE TRUNCATE ON public.agent_tool_call_cases FOR EACH STATEMENT EXECUTE FUNCTION public.agent_tool_call_cases_append_only();


--
-- Name: agent_tool_call_sources agent_tool_call_sources_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_call_sources_append_only BEFORE DELETE OR UPDATE ON public.agent_tool_call_sources FOR EACH ROW EXECUTE FUNCTION public.agent_tool_call_cases_append_only();


--
-- Name: agent_tool_call_sources agent_tool_call_sources_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_call_sources_no_truncate BEFORE TRUNCATE ON public.agent_tool_call_sources FOR EACH STATEMENT EXECUTE FUNCTION public.agent_tool_call_cases_append_only();


--
-- Name: agent_tool_calls agent_tool_calls_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_calls_append_only BEFORE DELETE OR UPDATE ON public.agent_tool_calls FOR EACH ROW EXECUTE FUNCTION public.agent_tool_calls_append_only();


--
-- Name: agent_tool_calls agent_tool_calls_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER agent_tool_calls_no_truncate BEFORE TRUNCATE ON public.agent_tool_calls FOR EACH STATEMENT EXECUTE FUNCTION public.agent_tool_calls_append_only();


--
-- Name: ai_usage_events ai_usage_events_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER ai_usage_events_append_only BEFORE DELETE OR UPDATE ON public.ai_usage_events FOR EACH ROW EXECUTE FUNCTION public.ai_usage_events_append_only();


--
-- Name: ai_usage_events ai_usage_events_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER ai_usage_events_no_truncate BEFORE TRUNCATE ON public.ai_usage_events FOR EACH STATEMENT EXECUTE FUNCTION public.ai_usage_events_append_only();


--
-- Name: finance_entries bank_reconciliation_block_reversal; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER bank_reconciliation_block_reversal BEFORE INSERT ON public.finance_entries FOR EACH ROW EXECUTE FUNCTION public.bank_reconciliation_block_matched_reversal();


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER bank_reconciliation_matches_guard AFTER INSERT OR DELETE OR UPDATE ON public.bank_reconciliation_matches FOR EACH ROW EXECUTE FUNCTION public.bank_reconciliation_match_guard();


--
-- Name: bank_statement_imports bank_statement_imports_account_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER bank_statement_imports_account_guard BEFORE INSERT ON public.bank_statement_imports FOR EACH ROW EXECUTE FUNCTION public.bank_statement_import_account_guard();


--
-- Name: bank_statement_lines bank_statement_lines_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER bank_statement_lines_guard BEFORE INSERT OR DELETE OR UPDATE ON public.bank_statement_lines FOR EACH ROW EXECUTE FUNCTION public.bank_statement_line_guard();


--
-- Name: case_expenses case_expense_client_fund_invoice_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_client_fund_invoice_guard BEFORE INSERT OR UPDATE OF invoice_id ON public.case_expenses FOR EACH ROW EXECUTE FUNCTION public.guard_case_expense_client_fund_statement();


--
-- Name: case_expenses case_expense_client_fund_pointer_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_client_fund_pointer_guard BEFORE UPDATE OF client_fund_statement_id ON public.case_expenses FOR EACH ROW EXECUTE FUNCTION public.guard_case_expense_client_fund_pointer_change();


--
-- Name: case_expenses case_expense_client_fund_reservation_agreement; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER case_expense_client_fund_reservation_agreement AFTER INSERT OR UPDATE ON public.case_expenses DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.check_case_expense_client_fund_from_expense();


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_opponent_reimbursements_guard BEFORE DELETE OR UPDATE ON public.case_expense_opponent_reimbursements FOR EACH ROW EXECUTE FUNCTION public.case_expense_opponent_reimbursements_guard();


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_opponent_reimbursements_no_truncate BEFORE TRUNCATE ON public.case_expense_opponent_reimbursements FOR EACH STATEMENT EXECUTE FUNCTION public.finance_title_no_truncate();


--
-- Name: case_expense_payment_links case_expense_payment_links_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_payment_links_guard BEFORE DELETE OR UPDATE ON public.case_expense_payment_links FOR EACH ROW EXECUTE FUNCTION public.case_expense_payment_links_guard();


--
-- Name: case_expense_receipts case_expense_receipts_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_receipts_guard BEFORE DELETE OR UPDATE ON public.case_expense_receipts FOR EACH ROW EXECUTE FUNCTION public.case_expense_receipts_guard();


--
-- Name: case_expense_receipts case_expense_receipts_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_receipts_no_truncate BEFORE TRUNCATE ON public.case_expense_receipts FOR EACH STATEMENT EXECUTE FUNCTION public.case_expense_receipts_no_truncate();


--
-- Name: case_expenses case_expense_reservation_agreement; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER case_expense_reservation_agreement AFTER INSERT OR UPDATE ON public.case_expenses DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.check_case_expense_reservation_from_expense();


--
-- Name: case_expense_settlement_allocations case_expense_settlement_allocations_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_settlement_allocations_guard BEFORE DELETE OR UPDATE ON public.case_expense_settlement_allocations FOR EACH ROW EXECUTE FUNCTION public.case_expense_settlement_allocations_guard();


--
-- Name: case_expense_settlement_allocations case_expense_settlement_allocations_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_settlement_allocations_no_truncate BEFORE TRUNCATE ON public.case_expense_settlement_allocations FOR EACH STATEMENT EXECUTE FUNCTION public.finance_title_no_truncate();


--
-- Name: case_expense_title_links case_expense_title_invoice_reservation; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_title_invoice_reservation BEFORE INSERT OR UPDATE OF active ON public.case_expense_title_links FOR EACH ROW EXECUTE FUNCTION public.guard_case_expense_title_invoice_reservation();


--
-- Name: case_expense_title_links case_expense_title_links_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expense_title_links_guard BEFORE DELETE OR UPDATE ON public.case_expense_title_links FOR EACH ROW EXECUTE FUNCTION public.case_expense_title_links_guard();


--
-- Name: case_expenses case_expenses_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expenses_guard BEFORE DELETE OR UPDATE ON public.case_expenses FOR EACH ROW EXECUTE FUNCTION public.case_expenses_guard();


--
-- Name: case_expenses case_expenses_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_expenses_no_truncate BEFORE TRUNCATE ON public.case_expenses FOR EACH STATEMENT EXECUTE FUNCTION public.case_expenses_no_truncate();


--
-- Name: case_fee_agreements case_fee_agreement_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_agreement_immutable BEFORE DELETE OR UPDATE ON public.case_fee_agreements FOR EACH ROW EXECUTE FUNCTION public.case_fee_agreement_immutable();


--
-- Name: case_fee_events case_fee_cancel_history_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_cancel_history_guard BEFORE UPDATE OF stage ON public.case_fee_events FOR EACH ROW EXECUTE FUNCTION public.case_fee_cancel_history_guard();


--
-- Name: case_fee_destaque_requests case_fee_destaque_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_destaque_guard BEFORE DELETE OR UPDATE ON public.case_fee_destaque_requests FOR EACH ROW EXECUTE FUNCTION public.case_fee_destaque_guard();


--
-- Name: case_fee_distributions case_fee_distribution_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_distribution_immutable BEFORE DELETE OR UPDATE ON public.case_fee_distributions FOR EACH ROW EXECUTE FUNCTION public.case_fee_distribution_immutable();


--
-- Name: case_fee_event_titles case_fee_event_title_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_event_title_immutable BEFORE DELETE OR UPDATE ON public.case_fee_event_titles FOR EACH ROW EXECUTE FUNCTION public.case_fee_event_title_immutable();


--
-- Name: case_fee_events case_fee_event_transition_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_event_transition_guard BEFORE DELETE OR UPDATE ON public.case_fee_events FOR EACH ROW EXECUTE FUNCTION public.case_fee_event_transition_guard();


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_reciprocal_immutable BEFORE DELETE OR UPDATE ON public.case_fee_reciprocal_obligations FOR EACH ROW EXECUTE FUNCTION public.case_fee_reciprocal_immutable();


--
-- Name: sucumbencia_split_agreements case_fee_split_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_split_immutable BEFORE DELETE OR UPDATE ON public.sucumbencia_split_agreements FOR EACH ROW EXECUTE FUNCTION public.case_fee_split_immutable();


--
-- Name: finance_titles case_fee_title_cancel_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_title_cancel_guard BEFORE UPDATE OF status ON public.finance_titles FOR EACH ROW EXECUTE FUNCTION public.case_fee_title_cancel_guard();


--
-- Name: case_fee_event_transitions case_fee_transition_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER case_fee_transition_immutable BEFORE DELETE OR UPDATE ON public.case_fee_event_transitions FOR EACH ROW EXECUTE FUNCTION public.case_fee_transition_immutable();


--
-- Name: client_fund_statement_items client_fund_allocation_limit; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_allocation_limit BEFORE INSERT ON public.client_fund_statement_items FOR EACH ROW EXECUTE FUNCTION public.enforce_client_fund_allocation_limit();


--
-- Name: client_fund_statement_expenses client_fund_expense_reservation_agreement; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER client_fund_expense_reservation_agreement AFTER INSERT ON public.client_fund_statement_expenses DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.check_case_expense_client_fund_from_statement_expense();


--
-- Name: client_fund_statement_expenses client_fund_expense_statement_once; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_expense_statement_once BEFORE INSERT ON public.client_fund_statement_expenses FOR EACH ROW EXECUTE FUNCTION public.enforce_client_fund_expense_statement_once();


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversal_validate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_receipt_reversal_validate BEFORE INSERT ON public.client_fund_receipt_reversals FOR EACH ROW EXECUTE FUNCTION public.validate_client_fund_receipt_reversal();


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_receipt_reversals_immutable BEFORE DELETE OR UPDATE ON public.client_fund_receipt_reversals FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_receipt_reversals_no_truncate BEFORE TRUNCATE ON public.client_fund_receipt_reversals FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_receipts client_fund_receipts_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_receipts_immutable BEFORE DELETE OR UPDATE ON public.client_fund_receipts FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_receipts client_fund_receipts_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_receipts_no_truncate BEFORE TRUNCATE ON public.client_fund_receipts FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_expenses_immutable BEFORE DELETE OR UPDATE ON public.client_fund_statement_expenses FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_expenses_no_truncate BEFORE TRUNCATE ON public.client_fund_statement_expenses FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_fee_settlements_immutable BEFORE DELETE OR UPDATE ON public.client_fund_statement_fee_settlements FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_fee_settlements_no_truncate BEFORE TRUNCATE ON public.client_fund_statement_fee_settlements FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_items client_fund_statement_items_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_items_immutable BEFORE DELETE OR UPDATE ON public.client_fund_statement_items FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_items client_fund_statement_items_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_items_no_truncate BEFORE TRUNCATE ON public.client_fund_statement_items FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_reversals client_fund_statement_reversal_releases_expenses; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_reversal_releases_expenses AFTER INSERT ON public.client_fund_statement_reversals FOR EACH ROW EXECUTE FUNCTION public.release_client_fund_expense_reservations();


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_reversals_immutable BEFORE DELETE OR UPDATE ON public.client_fund_statement_reversals FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statement_reversals_no_truncate BEFORE TRUNCATE ON public.client_fund_statement_reversals FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statements client_fund_statements_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statements_immutable BEFORE DELETE OR UPDATE ON public.client_fund_statements FOR EACH ROW EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: client_fund_statements client_fund_statements_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER client_fund_statements_no_truncate BEFORE TRUNCATE ON public.client_fund_statements FOR EACH STATEMENT EXECUTE FUNCTION public.guard_client_fund_immutable();


--
-- Name: confidential_access_logs confidential_access_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER confidential_access_logs_append_only BEFORE DELETE OR UPDATE ON public.confidential_access_logs FOR EACH ROW EXECUTE FUNCTION public.reject_confidential_access_log_mutation();


--
-- Name: confidential_access_logs confidential_access_logs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER confidential_access_logs_no_truncate BEFORE TRUNCATE ON public.confidential_access_logs FOR EACH STATEMENT EXECUTE FUNCTION public.reject_confidential_access_log_mutation();


--
-- Name: conflict_clearances conflict_clearances_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER conflict_clearances_append_only BEFORE DELETE OR UPDATE OR TRUNCATE ON public.conflict_clearances FOR EACH STATEMENT EXECUTE FUNCTION public.reject_conflict_clearance_mutation();


--
-- Name: connector_audit_logs connector_audit_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER connector_audit_logs_append_only BEFORE DELETE OR UPDATE OR TRUNCATE ON public.connector_audit_logs FOR EACH STATEMENT EXECUTE FUNCTION public.connector_audit_logs_append_only();


--
-- Name: contact_consents contact_consents_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER contact_consents_append_only BEFORE DELETE OR UPDATE OR TRUNCATE ON public.contact_consents FOR EACH STATEMENT EXECUTE FUNCTION public.reject_contact_consent_mutation();


--
-- Name: contact_interactions contact_interactions_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER contact_interactions_append_only AFTER UPDATE ON public.contact_interactions FOR EACH ROW EXECUTE FUNCTION public.reject_contact_interaction_mutation();


--
-- Name: contact_interactions contact_interactions_clear_capture_entry; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER contact_interactions_clear_capture_entry AFTER DELETE ON public.contact_interactions FOR EACH ROW EXECUTE FUNCTION public.clear_capture_entry_interaction();


--
-- Name: contact_interactions contact_interactions_no_removal; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER contact_interactions_no_removal BEFORE DELETE OR TRUNCATE ON public.contact_interactions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_contact_interaction_mutation();


--
-- Name: crm_conflict_records crm_conflict_records_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER crm_conflict_records_guard BEFORE DELETE OR UPDATE ON public.crm_conflict_records FOR EACH ROW EXECUTE FUNCTION public.protect_crm_conflict_record();


--
-- Name: crm_conflict_records crm_conflict_records_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER crm_conflict_records_no_truncate BEFORE TRUNCATE ON public.crm_conflict_records FOR EACH STATEMENT EXECUTE FUNCTION public.protect_crm_conflict_record();


--
-- Name: data_subject_request_events data_subject_request_events_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER data_subject_request_events_append_only BEFORE DELETE OR UPDATE ON public.data_subject_request_events FOR EACH ROW EXECUTE FUNCTION public.reject_data_subject_request_event_mutation();


--
-- Name: data_subject_request_events data_subject_request_events_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER data_subject_request_events_no_truncate BEFORE TRUNCATE ON public.data_subject_request_events FOR EACH STATEMENT EXECUTE FUNCTION public.reject_data_subject_request_event_mutation();


--
-- Name: document_clause_versions document_clause_versions_no_mutation; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_clause_versions_no_mutation BEFORE DELETE OR UPDATE ON public.document_clause_versions FOR EACH ROW EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_clause_versions document_clause_versions_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_clause_versions_no_truncate BEFORE TRUNCATE ON public.document_clause_versions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_template_publications document_template_publications_no_mutation; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_template_publications_no_mutation BEFORE DELETE OR UPDATE ON public.document_template_publications FOR EACH ROW EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_template_publications document_template_publications_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_template_publications_no_truncate BEFORE TRUNCATE ON public.document_template_publications FOR EACH STATEMENT EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_template_versions document_template_versions_no_mutation; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_template_versions_no_mutation BEFORE DELETE OR UPDATE ON public.document_template_versions FOR EACH ROW EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_template_versions document_template_versions_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_template_versions_no_truncate BEFORE TRUNCATE ON public.document_template_versions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_document_template_history_mutation();


--
-- Name: document_validation_results document_validation_results_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_validation_results_append_only BEFORE DELETE OR UPDATE ON public.document_validation_results FOR EACH ROW EXECUTE FUNCTION public.document_validation_results_append_only();


--
-- Name: document_validation_results document_validation_results_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER document_validation_results_no_truncate BEFORE TRUNCATE ON public.document_validation_results FOR EACH STATEMENT EXECUTE FUNCTION public.document_validation_results_append_only();


--
-- Name: domicilio_openings domicilio_openings_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER domicilio_openings_append_only BEFORE DELETE OR UPDATE ON public.domicilio_openings FOR EACH ROW EXECUTE FUNCTION public.domicilio_openings_append_only();


--
-- Name: finance_accounts finance_accounts_no_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_accounts_no_delete BEFORE DELETE ON public.finance_accounts FOR EACH ROW EXECUTE FUNCTION public.finance_accounts_no_delete();


--
-- Name: finance_accounts finance_accounts_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_accounts_no_truncate BEFORE TRUNCATE ON public.finance_accounts FOR EACH STATEMENT EXECUTE FUNCTION public.finance_accounts_no_delete();


--
-- Name: finance_budget_lines finance_budget_lines_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_budget_lines_guard BEFORE DELETE OR UPDATE ON public.finance_budget_lines FOR EACH ROW EXECUTE FUNCTION public.finance_budget_guard();


--
-- Name: finance_budget_lines finance_budget_lines_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_budget_lines_no_truncate BEFORE TRUNCATE ON public.finance_budget_lines FOR EACH STATEMENT EXECUTE FUNCTION public.finance_budget_no_truncate();


--
-- Name: finance_budgets finance_budgets_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_budgets_guard BEFORE DELETE OR UPDATE ON public.finance_budgets FOR EACH ROW EXECUTE FUNCTION public.finance_budget_guard();


--
-- Name: finance_budgets finance_budgets_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_budgets_no_truncate BEFORE TRUNCATE ON public.finance_budgets FOR EACH STATEMENT EXECUTE FUNCTION public.finance_budget_no_truncate();


--
-- Name: finance_categories finance_categories_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_categories_guard BEFORE UPDATE OF code, nature ON public.finance_categories FOR EACH ROW EXECUTE FUNCTION public.finance_category_guard();


--
-- Name: finance_entries finance_entries_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_entries_append_only BEFORE INSERT OR DELETE OR UPDATE ON public.finance_entries FOR EACH ROW EXECUTE FUNCTION public.guard_finance_entry();


--
-- Name: finance_entries finance_entries_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_entries_no_truncate BEFORE TRUNCATE ON public.finance_entries FOR EACH STATEMENT EXECUTE FUNCTION public.guard_finance_entry();


--
-- Name: finance_entries finance_entries_title_settlement_reversal_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_entries_title_settlement_reversal_guard BEFORE INSERT ON public.finance_entries FOR EACH ROW EXECUTE FUNCTION public.guard_finance_title_settlement_reversal();


--
-- Name: finance_entries finance_reversal_check; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER finance_reversal_check AFTER INSERT ON public.finance_entries DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.validate_finance_reversal_group();


--
-- Name: invoices finance_tax_proceeding_invoice_delete_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_tax_proceeding_invoice_delete_guard BEFORE DELETE ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.finance_tax_proceeding_invoice_delete_guard();


--
-- Name: invoice_items finance_tax_proceeding_invoice_item_delete_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_tax_proceeding_invoice_item_delete_guard BEFORE DELETE ON public.invoice_items FOR EACH ROW EXECUTE FUNCTION public.finance_tax_proceeding_invoice_item_delete_guard();


--
-- Name: finance_categories finance_title_categories_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_title_categories_guard BEFORE UPDATE OF nature ON public.finance_categories FOR EACH ROW EXECUTE FUNCTION public.finance_title_category_guard();


--
-- Name: finance_titles finance_title_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_title_guard BEFORE INSERT OR DELETE OR UPDATE ON public.finance_titles FOR EACH ROW EXECUTE FUNCTION public.finance_title_guard();


--
-- Name: finance_title_settlements finance_title_settlement_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_title_settlement_guard BEFORE INSERT OR DELETE OR UPDATE ON public.finance_title_settlements FOR EACH ROW EXECUTE FUNCTION public.finance_title_settlement_guard();


--
-- Name: finance_title_settlements finance_title_settlement_status; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_title_settlement_status AFTER INSERT OR UPDATE ON public.finance_title_settlements FOR EACH ROW EXECUTE FUNCTION public.finance_title_settlement_status();


--
-- Name: finance_title_settlements finance_title_settlements_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_title_settlements_no_truncate BEFORE TRUNCATE ON public.finance_title_settlements FOR EACH STATEMENT EXECUTE FUNCTION public.finance_title_no_truncate();


--
-- Name: finance_titles finance_titles_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER finance_titles_no_truncate BEFORE TRUNCATE ON public.finance_titles FOR EACH STATEMENT EXECUTE FUNCTION public.finance_title_no_truncate();


--
-- Name: finance_entries finance_transfer_group_check; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER finance_transfer_group_check AFTER INSERT ON public.finance_entries DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.validate_finance_transfer_group();


--
-- Name: firm_user firm_user_check_supervision; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firm_user_check_supervision BEFORE INSERT OR UPDATE OF profile_id, profile_name, firm_id, supervision_kind, supervisor_membership_id ON public.firm_user FOR EACH ROW EXECUTE FUNCTION public.check_membership_supervision();


--
-- Name: firm_user firm_user_clear_crm_supervision; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firm_user_clear_crm_supervision AFTER UPDATE OF active, removed_at, profile_id, supervisor_membership_id ON public.firm_user FOR EACH ROW EXECUTE FUNCTION public.clear_crm_supervision();


--
-- Name: firm_user firm_user_clear_opportunity_assignments; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firm_user_clear_opportunity_assignments AFTER UPDATE OF active, profile_id ON public.firm_user FOR EACH ROW EXECUTE FUNCTION public.clear_ineligible_opportunity_assignments();


--
-- Name: firm_user firm_user_default_rate_band; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firm_user_default_rate_band BEFORE INSERT OR UPDATE OF firm_id, rate_band_id ON public.firm_user FOR EACH ROW EXECUTE FUNCTION public.firm_user_default_rate_band();


--
-- Name: firms firms_finance_defaults; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_finance_defaults BEFORE INSERT OR UPDATE OF legal_form, tax_regime ON public.firms FOR EACH ROW EXECUTE FUNCTION public.firms_finance_defaults();


--
-- Name: firms firms_finance_tax_proceeding_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_finance_tax_proceeding_guard BEFORE INSERT OR UPDATE OF finance_tax_proceeding_open, finance_tax_proceeding_note_encrypted ON public.firms FOR EACH ROW EXECUTE FUNCTION public.finance_tax_proceeding_note_guard();


--
-- Name: firms firms_seed_case_fee_categories; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_case_fee_categories AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.seed_case_fee_categories();


--
-- Name: firms firms_seed_finance_categories; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_finance_categories AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.seed_firm_finance_categories();


--
-- Name: firms firms_seed_funnel; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_funnel AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.seed_firm_funnel();


--
-- Name: firms firms_seed_payment_fee_category; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_payment_fee_category AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.seed_payment_fee_category();


--
-- Name: firms firms_seed_rate_bands; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_rate_bands AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.firms_seed_rate_bands();


--
-- Name: firms firms_seed_tax_profile; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER firms_seed_tax_profile AFTER INSERT ON public.firms FOR EACH ROW EXECUTE FUNCTION public.seed_firm_tax_profile();


--
-- Name: funnel_stages funnel_stages_protect_terminals; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER funnel_stages_protect_terminals BEFORE DELETE OR UPDATE OF firm_id, kind ON public.funnel_stages FOR EACH ROW WHEN (((old.kind)::text = ANY ((ARRAY['won'::character varying, 'lost'::character varying])::text[]))) EXECUTE FUNCTION public.protect_terminal_funnel_stages();


--
-- Name: proposals guard_proposal_version; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER guard_proposal_version BEFORE UPDATE ON public.proposals FOR EACH ROW EXECUTE FUNCTION public.guard_proposal_version();


--
-- Name: invoices invoice_cancel_releases_case_expenses; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_cancel_releases_case_expenses AFTER UPDATE OF status ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.release_case_expense_invoice_reservations();


--
-- Name: invoices invoice_cancel_releases_entries; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_cancel_releases_entries AFTER UPDATE OF status ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.release_invoice_entries_after_cancellation();


--
-- Name: invoices invoice_emit_links_expenses; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_emit_links_expenses AFTER UPDATE OF status ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.release_invoice_expense_title_links();


--
-- Name: invoice_items invoice_expense_item_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_expense_item_guard BEFORE INSERT OR UPDATE ON public.invoice_items FOR EACH ROW EXECUTE FUNCTION public.guard_invoice_expense_item();


--
-- Name: invoices invoice_expense_receivable_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_expense_receivable_guard BEFORE UPDATE OF status ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.guard_invoice_expense_receivable();


--
-- Name: invoice_items invoice_item_delete_releases_case_expense; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_item_delete_releases_case_expense AFTER DELETE ON public.invoice_items FOR EACH ROW EXECUTE FUNCTION public.release_case_expense_invoice_item();


--
-- Name: invoice_items invoice_item_reservation_agreement; Type: TRIGGER; Schema: public; Owner: -
--

CREATE CONSTRAINT TRIGGER invoice_item_reservation_agreement AFTER INSERT OR DELETE OR UPDATE ON public.invoice_items DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.check_case_expense_reservation_from_item();


--
-- Name: invoice_items invoice_items_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoice_items_guard BEFORE INSERT OR DELETE OR UPDATE ON public.invoice_items FOR EACH ROW EXECUTE FUNCTION public.guard_invoice_item();


--
-- Name: invoices invoices_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER invoices_guard BEFORE DELETE OR UPDATE ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.guard_invoice();


--
-- Name: opportunities opportunities_check_assistant; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER opportunities_check_assistant BEFORE INSERT OR UPDATE OF responsible_member_id, assistant_membership_id, firm_id ON public.opportunities FOR EACH ROW EXECUTE FUNCTION public.check_opportunity_assistant();


--
-- Name: opportunities opportunities_sync_follow_up_responsible; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER opportunities_sync_follow_up_responsible AFTER UPDATE OF responsible_member_id ON public.opportunities FOR EACH ROW WHEN ((old.responsible_member_id IS DISTINCT FROM new.responsible_member_id)) EXECUTE FUNCTION public.sync_follow_up_responsible();


--
-- Name: portal_audit_logs portal_audit_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER portal_audit_logs_append_only BEFORE DELETE OR UPDATE ON public.portal_audit_logs FOR EACH ROW EXECUTE FUNCTION public.reject_portal_audit_log_mutation();


--
-- Name: portal_audit_logs portal_audit_logs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER portal_audit_logs_no_truncate BEFORE TRUNCATE ON public.portal_audit_logs FOR EACH STATEMENT EXECUTE FUNCTION public.reject_portal_audit_log_mutation();


--
-- Name: proposals proposals_no_issued_removal; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER proposals_no_issued_removal BEFORE DELETE ON public.proposals FOR EACH ROW EXECUTE FUNCTION public.protect_issued_proposal_removal();


--
-- Name: proposals proposals_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER proposals_no_truncate BEFORE TRUNCATE ON public.proposals FOR EACH STATEMENT EXECUTE FUNCTION public.protect_issued_proposal_removal();


--
-- Name: sealed_case_views sealed_case_views_no_update_or_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER sealed_case_views_no_update_or_delete BEFORE DELETE OR UPDATE ON public.sealed_case_views FOR EACH ROW EXECUTE FUNCTION public.sealed_case_views_append_only();


--
-- Name: security_incident_events security_incident_events_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER security_incident_events_append_only BEFORE DELETE OR UPDATE ON public.security_incident_events FOR EACH ROW EXECUTE FUNCTION public.reject_security_incident_event_mutation();


--
-- Name: security_incident_events security_incident_events_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER security_incident_events_no_truncate BEFORE TRUNCATE ON public.security_incident_events FOR EACH STATEMENT EXECUTE FUNCTION public.reject_security_incident_event_mutation();


--
-- Name: signature_events signature_events_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER signature_events_append_only BEFORE DELETE OR UPDATE ON public.signature_events FOR EACH ROW EXECUTE FUNCTION public.reject_signature_event_mutation();


--
-- Name: signature_events signature_events_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER signature_events_no_truncate BEFORE TRUNCATE ON public.signature_events FOR EACH STATEMENT EXECUTE FUNCTION public.reject_signature_event_mutation();


--
-- Name: signature_requests signature_requests_closed_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER signature_requests_closed_at BEFORE UPDATE ON public.signature_requests FOR EACH ROW EXECUTE FUNCTION public.set_signature_request_closed_at();


--
-- Name: tax_period_confirmations tax_period_confirmations_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER tax_period_confirmations_append_only BEFORE DELETE OR UPDATE ON public.tax_period_confirmations FOR EACH ROW EXECUTE FUNCTION public.reject_tax_confirmation_mutation();


--
-- Name: tax_period_confirmations tax_period_confirmations_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER tax_period_confirmations_no_truncate BEFORE TRUNCATE ON public.tax_period_confirmations FOR EACH STATEMENT EXECUTE FUNCTION public.reject_tax_confirmation_mutation();


--
-- Name: time_entries time_entries_billed_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER time_entries_billed_immutable BEFORE DELETE OR UPDATE ON public.time_entries FOR EACH ROW EXECUTE FUNCTION public.guard_billed_time_entry();


--
-- Name: time_entries time_entries_day_total; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER time_entries_day_total BEFORE INSERT OR UPDATE OF minutes, worked_on, membership_id ON public.time_entries FOR EACH ROW EXECUTE FUNCTION public.guard_time_entry_day_total();


--
-- Name: time_entries time_entries_invoice_guard; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER time_entries_invoice_guard BEFORE UPDATE OF invoice_id ON public.time_entries FOR EACH ROW EXECUTE FUNCTION public.guard_invoice_time_entry();


--
-- Name: time_entries time_entries_transition; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER time_entries_transition BEFORE UPDATE ON public.time_entries FOR EACH ROW EXECUTE FUNCTION public.guard_time_entry_transition();


--
-- Name: vault_access_logs vault_access_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_access_logs_append_only BEFORE DELETE OR UPDATE OR TRUNCATE ON public.vault_access_logs FOR EACH STATEMENT EXECUTE FUNCTION public.vault_access_logs_append_only();


--
-- Name: vault_disposal_terms vault_disposal_terms_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_disposal_terms_append_only BEFORE DELETE OR UPDATE ON public.vault_disposal_terms FOR EACH ROW EXECUTE FUNCTION public.reject_vault_disposal_term_mutation();


--
-- Name: vault_disposal_terms vault_disposal_terms_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_disposal_terms_no_truncate BEFORE TRUNCATE ON public.vault_disposal_terms FOR EACH STATEMENT EXECUTE FUNCTION public.reject_vault_disposal_term_mutation();


--
-- Name: vault_document_lifecycle_logs vault_document_lifecycle_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_document_lifecycle_logs_append_only BEFORE DELETE OR UPDATE ON public.vault_document_lifecycle_logs FOR EACH ROW EXECUTE FUNCTION public.reject_vault_lifecycle_log_mutation();


--
-- Name: vault_document_lifecycle_logs vault_document_lifecycle_logs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_document_lifecycle_logs_no_truncate BEFORE TRUNCATE ON public.vault_document_lifecycle_logs FOR EACH STATEMENT EXECUTE FUNCTION public.reject_vault_lifecycle_log_mutation();


--
-- Name: vault_document_versions vault_document_versions_immutable; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_document_versions_immutable BEFORE DELETE OR UPDATE ON public.vault_document_versions FOR EACH ROW EXECUTE FUNCTION public.reject_vault_document_version_mutation();


--
-- Name: vault_document_versions vault_document_versions_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER vault_document_versions_no_truncate BEFORE TRUNCATE ON public.vault_document_versions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_vault_document_version_mutation();


--
-- Name: access_reviews access_reviews_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_reviews
    ADD CONSTRAINT access_reviews_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: access_reviews access_reviews_reviewed_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.access_reviews
    ADD CONSTRAINT access_reviews_reviewed_by_user_id_fkey FOREIGN KEY (reviewed_by_user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: activity_log activity_log_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.activity_log
    ADD CONSTRAINT activity_log_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE SET NULL;


--
-- Name: activity_log activity_log_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.activity_log
    ADD CONSTRAINT activity_log_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: agent_messages agent_messages_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages
    ADD CONSTRAINT agent_messages_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_messages agent_messages_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages
    ADD CONSTRAINT agent_messages_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_messages agent_messages_firm_id_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages
    ADD CONSTRAINT agent_messages_firm_id_session_id_fkey FOREIGN KEY (firm_id, session_id) REFERENCES public.agent_sessions(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_messages agent_messages_firm_id_subtask_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_messages
    ADD CONSTRAINT agent_messages_firm_id_subtask_id_fkey FOREIGN KEY (firm_id, subtask_id) REFERENCES public.agent_subtasks(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_plan_revisions agent_plan_revisions_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_plan_revisions
    ADD CONSTRAINT agent_plan_revisions_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_plan_revisions agent_plan_revisions_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_plan_revisions
    ADD CONSTRAINT agent_plan_revisions_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_plan_revisions agent_plan_revisions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_plan_revisions
    ADD CONSTRAINT agent_plan_revisions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_proposals agent_proposals_decided_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_decided_by_id_fkey FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_proposals agent_proposals_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_proposals agent_proposals_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_proposals agent_proposals_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_proposals agent_proposals_firm_id_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_session_id_fkey FOREIGN KEY (firm_id, session_id) REFERENCES public.agent_sessions(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_proposals agent_proposals_firm_id_subtask_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_proposals
    ADD CONSTRAINT agent_proposals_firm_id_subtask_id_fkey FOREIGN KEY (firm_id, subtask_id) REFERENCES public.agent_subtasks(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_run_attachments agent_run_attachments_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments
    ADD CONSTRAINT agent_run_attachments_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_run_attachments agent_run_attachments_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments
    ADD CONSTRAINT agent_run_attachments_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_run_attachments agent_run_attachments_firm_id_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments
    ADD CONSTRAINT agent_run_attachments_firm_id_session_id_fkey FOREIGN KEY (firm_id, session_id) REFERENCES public.agent_sessions(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_run_attachments agent_run_attachments_firm_id_vault_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_run_attachments
    ADD CONSTRAINT agent_run_attachments_firm_id_vault_document_id_fkey FOREIGN KEY (firm_id, vault_document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_runs agent_runs_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_runs agent_runs_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_runs agent_runs_firm_id_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_firm_id_session_id_fkey FOREIGN KEY (firm_id, session_id) REFERENCES public.agent_sessions(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_runs agent_runs_plan_approved_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_plan_approved_by_id_fkey FOREIGN KEY (plan_approved_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_runs agent_runs_plan_cancelled_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_plan_cancelled_by_id_fkey FOREIGN KEY (plan_cancelled_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_runs agent_runs_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_sessions agent_sessions_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions
    ADD CONSTRAINT agent_sessions_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_sessions agent_sessions_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions
    ADD CONSTRAINT agent_sessions_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_sessions agent_sessions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_sessions
    ADD CONSTRAINT agent_sessions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: agent_subtasks agent_subtasks_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_subtasks
    ADD CONSTRAINT agent_subtasks_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_subtasks agent_subtasks_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_subtasks
    ADD CONSTRAINT agent_subtasks_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE CASCADE;


--
-- Name: agent_tool_call_cases agent_tool_call_cases_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_cases
    ADD CONSTRAINT agent_tool_call_cases_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_tool_call_cases agent_tool_call_cases_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_cases
    ADD CONSTRAINT agent_tool_call_cases_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_call_cases agent_tool_call_cases_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_cases
    ADD CONSTRAINT agent_tool_call_cases_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_call_cases agent_tool_call_cases_firm_id_tool_call_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_cases
    ADD CONSTRAINT agent_tool_call_cases_firm_id_tool_call_id_fkey FOREIGN KEY (firm_id, tool_call_id) REFERENCES public.agent_tool_calls(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_call_sources agent_tool_call_sources_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_sources
    ADD CONSTRAINT agent_tool_call_sources_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_call_sources agent_tool_call_sources_firm_id_tool_call_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_call_sources
    ADD CONSTRAINT agent_tool_call_sources_firm_id_tool_call_id_fkey FOREIGN KEY (firm_id, tool_call_id) REFERENCES public.agent_tool_calls(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_calls agent_tool_calls_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls
    ADD CONSTRAINT agent_tool_calls_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: agent_tool_calls agent_tool_calls_firm_id_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls
    ADD CONSTRAINT agent_tool_calls_firm_id_run_id_fkey FOREIGN KEY (firm_id, run_id) REFERENCES public.agent_runs(firm_id, id) ON DELETE RESTRICT;


--
-- Name: agent_tool_calls agent_tool_calls_firm_id_subtask_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.agent_tool_calls
    ADD CONSTRAINT agent_tool_calls_firm_id_subtask_id_fkey FOREIGN KEY (firm_id, subtask_id) REFERENCES public.agent_subtasks(firm_id, id) ON DELETE RESTRICT;


--
-- Name: ai_usage_events ai_usage_events_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ai_usage_events
    ADD CONSTRAINT ai_usage_events_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: appointments appointments_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments
    ADD CONSTRAINT appointments_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: appointments appointments_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments
    ADD CONSTRAINT appointments_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: appointments appointments_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments
    ADD CONSTRAINT appointments_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE SET NULL;


--
-- Name: appointments appointments_responsible_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.appointments
    ADD CONSTRAINT appointments_responsible_user_id_foreign FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_line_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_line_id_fkey FOREIGN KEY (firm_id, line_id) REFERENCES public.bank_statement_lines(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_matched_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_matched_by_fkey FOREIGN KEY (firm_id, matched_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_reconciliation_matches bank_reconciliation_matches_firm_id_unmatched_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_reconciliation_matches
    ADD CONSTRAINT bank_reconciliation_matches_firm_id_unmatched_by_fkey FOREIGN KEY (firm_id, unmatched_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_statement_imports bank_statement_imports_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports
    ADD CONSTRAINT bank_statement_imports_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_statement_imports bank_statement_imports_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports
    ADD CONSTRAINT bank_statement_imports_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_statement_imports bank_statement_imports_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_imports
    ADD CONSTRAINT bank_statement_imports_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: bank_statement_lines bank_statement_lines_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: bank_statement_lines bank_statement_lines_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: bank_statement_lines bank_statement_lines_firm_id_import_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bank_statement_lines
    ADD CONSTRAINT bank_statement_lines_firm_id_import_id_fkey FOREIGN KEY (firm_id, import_id) REFERENCES public.bank_statement_imports(firm_id, id) ON DELETE RESTRICT;


--
-- Name: break_glass_requests break_glass_requests_decided_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests
    ADD CONSTRAINT break_glass_requests_decided_by_user_id_fkey FOREIGN KEY (decided_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: break_glass_requests break_glass_requests_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests
    ADD CONSTRAINT break_glass_requests_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: break_glass_requests break_glass_requests_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests
    ADD CONSTRAINT break_glass_requests_legal_case_id_fkey FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: break_glass_requests break_glass_requests_requester_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.break_glass_requests
    ADD CONSTRAINT break_glass_requests_requester_user_id_fkey FOREIGN KEY (requester_user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: caderno_runs caderno_runs_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.caderno_runs
    ADD CONSTRAINT caderno_runs_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: calendar_entries calendar_entries_court_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_court_id_foreign FOREIGN KEY (court_id) REFERENCES public.courts(id) ON DELETE SET NULL;


--
-- Name: calendar_entries calendar_entries_court_unit_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_court_unit_id_foreign FOREIGN KEY (court_unit_id) REFERENCES public.court_units(id) ON DELETE SET NULL;


--
-- Name: calendar_entries calendar_entries_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: calendar_entries calendar_entries_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.calendar_entries
    ADD CONSTRAINT calendar_entries_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: case_billing_configs case_billing_configs_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_billing_configs
    ADD CONSTRAINT case_billing_configs_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: case_billing_configs case_billing_configs_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_billing_configs
    ADD CONSTRAINT case_billing_configs_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE CASCADE;


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursemen_firm_id_client_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursemen_firm_id_client_entry_id_fkey FOREIGN KEY (firm_id, client_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursements_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursements_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_firm_id_expense_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursements_firm_id_expense_id_fkey FOREIGN KEY (firm_id, expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_opponent_reimbursements case_expense_opponent_reimbursements_firm_id_firm_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_opponent_reimbursements
    ADD CONSTRAINT case_expense_opponent_reimbursements_firm_id_firm_entry_id_fkey FOREIGN KEY (firm_id, firm_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_payment_links case_expense_payment_links_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_payment_links
    ADD CONSTRAINT case_expense_payment_links_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_payment_links case_expense_payment_links_firm_id_expense_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_payment_links
    ADD CONSTRAINT case_expense_payment_links_firm_id_expense_id_fkey FOREIGN KEY (firm_id, expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_receipt_deletion_outbox case_expense_receipt_deletion_outbox_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipt_deletion_outbox
    ADD CONSTRAINT case_expense_receipt_deletion_outbox_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: case_expense_receipts case_expense_receipts_firm_id_expense_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_receipts
    ADD CONSTRAINT case_expense_receipts_firm_id_expense_id_fkey FOREIGN KEY (firm_id, expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_settlement_allocations case_expense_settlement_alloca_firm_id_expense_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_settlement_allocations
    ADD CONSTRAINT case_expense_settlement_alloca_firm_id_expense_id_title_id_fkey FOREIGN KEY (firm_id, expense_id, title_id) REFERENCES public.case_expense_title_links(firm_id, expense_id, title_id) ON DELETE RESTRICT;


--
-- Name: case_expense_settlement_allocations case_expense_settlement_allocations_firm_id_settlement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_settlement_allocations
    ADD CONSTRAINT case_expense_settlement_allocations_firm_id_settlement_id_fkey FOREIGN KEY (firm_id, settlement_id) REFERENCES public.finance_title_settlements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_title_links case_expense_title_links_firm_id_expense_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_title_links
    ADD CONSTRAINT case_expense_title_links_firm_id_expense_id_fkey FOREIGN KEY (firm_id, expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expense_title_links case_expense_title_links_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expense_title_links
    ADD CONSTRAINT case_expense_title_links_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_client_fund_statement_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_client_fund_statement_fk FOREIGN KEY (firm_id, client_fund_statement_id) REFERENCES public.client_fund_statements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_firm_id_category_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_firm_id_category_id_fkey FOREIGN KEY (firm_id, category_id) REFERENCES public.finance_categories(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_expenses case_expenses_invoice_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_expenses
    ADD CONSTRAINT case_expenses_invoice_fk FOREIGN KEY (firm_id, invoice_id) REFERENCES public.invoices(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_client_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_client_contact_id_fkey FOREIGN KEY (firm_id, client_contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_agreements case_fee_agreements_firm_id_supersedes_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_agreements
    ADD CONSTRAINT case_fee_agreements_firm_id_supersedes_id_fkey FOREIGN KEY (firm_id, supersedes_id) REFERENCES public.case_fee_agreements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_agreement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_agreement_id_fkey FOREIGN KEY (firm_id, agreement_id) REFERENCES public.case_fee_agreements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_event_id_fkey FOREIGN KEY (firm_id, event_id) REFERENCES public.case_fee_events(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_destaque_requests case_fee_destaque_requests_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_destaque_requests
    ADD CONSTRAINT case_fee_destaque_requests_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_distributions case_fee_distributions_firm_id_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_firm_id_event_id_fkey FOREIGN KEY (firm_id, event_id) REFERENCES public.case_fee_events(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_distributions case_fee_distributions_firm_id_finance_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_firm_id_finance_title_id_fkey FOREIGN KEY (firm_id, finance_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_distributions case_fee_distributions_firm_id_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_distributions
    ADD CONSTRAINT case_fee_distributions_firm_id_member_id_fkey FOREIGN KEY (firm_id, member_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_event_id_fkey FOREIGN KEY (firm_id, event_id) REFERENCES public.case_fee_events(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_finance_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_finance_title_id_fkey FOREIGN KEY (firm_id, finance_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_member_id_fkey FOREIGN KEY (firm_id, member_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_titles case_fee_event_titles_firm_id_supersedes_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_titles
    ADD CONSTRAINT case_fee_event_titles_firm_id_supersedes_id_fkey FOREIGN KEY (firm_id, supersedes_id) REFERENCES public.case_fee_event_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_transitions case_fee_event_transitions_firm_id_actor_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_transitions
    ADD CONSTRAINT case_fee_event_transitions_firm_id_actor_membership_id_fkey FOREIGN KEY (firm_id, actor_membership_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_event_transitions case_fee_event_transitions_firm_id_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_event_transitions
    ADD CONSTRAINT case_fee_event_transitions_firm_id_event_id_fkey FOREIGN KEY (firm_id, event_id) REFERENCES public.case_fee_events(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_agreement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_agreement_id_fkey FOREIGN KEY (firm_id, agreement_id) REFERENCES public.case_fee_agreements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_client_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_client_contact_id_fkey FOREIGN KEY (firm_id, client_contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_opposing_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_opposing_contact_id_fkey FOREIGN KEY (firm_id, opposing_contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_receivable_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_receivable_title_id_fkey FOREIGN KEY (firm_id, receivable_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_responsible_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_responsible_membership_id_fkey FOREIGN KEY (firm_id, responsible_membership_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_events case_fee_events_firm_id_settlement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_events
    ADD CONSTRAINT case_fee_events_firm_id_settlement_id_fkey FOREIGN KEY (firm_id, settlement_id) REFERENCES public.finance_title_settlements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_firm_id_client_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_firm_id_client_contact_id_fkey FOREIGN KEY (firm_id, client_contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_fee_reciprocal_obligations case_fee_reciprocal_obligations_firm_id_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_fee_reciprocal_obligations
    ADD CONSTRAINT case_fee_reciprocal_obligations_firm_id_event_id_fkey FOREIGN KEY (firm_id, event_id) REFERENCES public.case_fee_events(firm_id, id) ON DELETE RESTRICT;


--
-- Name: case_members case_members_added_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_added_by_id_foreign FOREIGN KEY (added_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: case_members case_members_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: case_members case_members_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: case_members case_members_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_members
    ADD CONSTRAINT case_members_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: case_rate_overrides case_rate_overrides_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_rate_overrides
    ADD CONSTRAINT case_rate_overrides_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE CASCADE;


--
-- Name: case_rate_overrides case_rate_overrides_firm_id_rate_band_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.case_rate_overrides
    ADD CONSTRAINT case_rate_overrides_firm_id_rate_band_id_fkey FOREIGN KEY (firm_id, rate_band_id) REFERENCES public.rate_bands(firm_id, id) ON DELETE CASCADE;


--
-- Name: channel_capture_entries channel_capture_entries_assigned_by_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_assigned_by_fk FOREIGN KEY (assigned_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: channel_capture_entries channel_capture_entries_assigned_user_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_assigned_user_fk FOREIGN KEY (assigned_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: channel_capture_entries channel_capture_entries_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: channel_capture_entries channel_capture_entries_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: channel_capture_entries channel_capture_entries_handled_by_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_handled_by_fk FOREIGN KEY (handled_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: channel_capture_entries channel_capture_entries_portal_req_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_portal_req_fk FOREIGN KEY (portal_requirement_id) REFERENCES public.document_requirements(id) ON DELETE SET NULL;


--
-- Name: channel_capture_entries channel_capture_entries_whatsapp_thread_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_entries
    ADD CONSTRAINT channel_capture_entries_whatsapp_thread_fk FOREIGN KEY (whatsapp_thread_id) REFERENCES public.whatsapp_threads(id) ON DELETE SET NULL;


--
-- Name: channel_capture_hourly_caps channel_capture_hourly_caps_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_capture_hourly_caps
    ADD CONSTRAINT channel_capture_hourly_caps_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: client_fund_bank_details client_fund_bank_details_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_bank_details
    ADD CONSTRAINT client_fund_bank_details_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_critical_tasks client_fund_critical_tasks_firm_id_receipt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_critical_tasks
    ADD CONSTRAINT client_fund_critical_tasks_firm_id_receipt_id_fkey FOREIGN KEY (firm_id, receipt_id) REFERENCES public.client_fund_receipts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_critical_tasks client_fund_critical_tasks_task_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_critical_tasks
    ADD CONSTRAINT client_fund_critical_tasks_task_id_fkey FOREIGN KEY (task_id) REFERENCES public.tasks(id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_item_expense_liability_entry_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_item_expense_liability_entry_fk FOREIGN KEY (firm_id, expense_liability_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_item_fee_liability_entry_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_item_fee_liability_entry_fk FOREIGN KEY (firm_id, fee_liability_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_item_tax_liability_entry_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_item_tax_liability_entry_fk FOREIGN KEY (firm_id, tax_liability_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_receipt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_receipt_id_fkey FOREIGN KEY (firm_id, receipt_id) REFERENCES public.client_fund_receipts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipt_reversals client_fund_receipt_reversals_firm_id_reversal_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipt_reversals
    ADD CONSTRAINT client_fund_receipt_reversals_firm_id_reversal_entry_id_fkey FOREIGN KEY (firm_id, reversal_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: client_fund_receipts client_fund_receipts_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_receipts
    ADD CONSTRAINT client_fund_receipts_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_case_fee_agreement_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_case_fee_agreement_fk FOREIGN KEY (firm_id, case_fee_agreement_id) REFERENCES public.case_fee_agreements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_counters client_fund_statement_counters_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_counters
    ADD CONSTRAINT client_fund_statement_counters_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_expenses
    ADD CONSTRAINT client_fund_statement_expenses_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_firm_id_expense_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_expenses
    ADD CONSTRAINT client_fund_statement_expenses_firm_id_expense_id_fkey FOREIGN KEY (firm_id, expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_expenses client_fund_statement_expenses_firm_id_statement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_expenses
    ADD CONSTRAINT client_fund_statement_expenses_firm_id_statement_id_fkey FOREIGN KEY (firm_id, statement_id) REFERENCES public.client_fund_statements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlement_firm_id_settlement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_fee_settlements
    ADD CONSTRAINT client_fund_statement_fee_settlement_firm_id_settlement_id_fkey FOREIGN KEY (firm_id, settlement_id) REFERENCES public.finance_title_settlements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_firm_id_statement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_fee_settlements
    ADD CONSTRAINT client_fund_statement_fee_settlements_firm_id_statement_id_fkey FOREIGN KEY (firm_id, statement_id) REFERENCES public.client_fund_statements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_fee_settlements client_fund_statement_fee_settlements_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_fee_settlements
    ADD CONSTRAINT client_fund_statement_fee_settlements_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_authorization_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_authorization_id_fkey FOREIGN KEY (firm_id, authorization_id) REFERENCES public.fee_retention_authorizations(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_fee_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_fee_entry_id_fkey FOREIGN KEY (firm_id, fee_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_net_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_net_entry_id_fkey FOREIGN KEY (firm_id, payout_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_receipt_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_receipt_id_fkey FOREIGN KEY (firm_id, receipt_id) REFERENCES public.client_fund_receipts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_items client_fund_statement_items_firm_id_statement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_items
    ADD CONSTRAINT client_fund_statement_items_firm_id_statement_id_fkey FOREIGN KEY (firm_id, statement_id) REFERENCES public.client_fund_statements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals
    ADD CONSTRAINT client_fund_statement_reversals_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statement_reversals client_fund_statement_reversals_firm_id_statement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statement_reversals
    ADD CONSTRAINT client_fund_statement_reversals_firm_id_statement_id_fkey FOREIGN KEY (firm_id, statement_id) REFERENCES public.client_fund_statements(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statements client_fund_statements_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statements client_fund_statements_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statements client_fund_statements_firm_id_destination_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_destination_account_id_fkey FOREIGN KEY (firm_id, destination_account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: client_fund_statements client_fund_statements_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: client_fund_statements client_fund_statements_firm_id_holding_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_fund_statements
    ADD CONSTRAINT client_fund_statements_firm_id_holding_account_id_fkey FOREIGN KEY (firm_id, holding_account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: collection_outbox collection_outbox_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox
    ADD CONSTRAINT collection_outbox_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: collection_outbox collection_outbox_firm_id_reminder_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox
    ADD CONSTRAINT collection_outbox_firm_id_reminder_id_fkey FOREIGN KEY (firm_id, reminder_id) REFERENCES public.collection_reminders(firm_id, id) ON DELETE RESTRICT;


--
-- Name: collection_outbox collection_outbox_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_outbox
    ADD CONSTRAINT collection_outbox_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: collection_reminders collection_reminders_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_reminders
    ADD CONSTRAINT collection_reminders_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: conflict_clearances conflict_clearances_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.conflict_clearances
    ADD CONSTRAINT conflict_clearances_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id);


--
-- Name: conflict_clearances conflict_clearances_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.conflict_clearances
    ADD CONSTRAINT conflict_clearances_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: conflict_clearances conflict_clearances_firm_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.conflict_clearances
    ADD CONSTRAINT conflict_clearances_firm_id_opportunity_id_fkey FOREIGN KEY (firm_id, opportunity_id) REFERENCES public.opportunities(firm_id, id);


--
-- Name: connector_audit_logs connector_audit_logs_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_audit_logs
    ADD CONSTRAINT connector_audit_logs_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: connector_connections connector_connections_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_connections
    ADD CONSTRAINT connector_connections_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: connector_connections connector_connections_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_connections
    ADD CONSTRAINT connector_connections_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: connector_oauth_states connector_oauth_states_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_oauth_states
    ADD CONSTRAINT connector_oauth_states_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: connector_oauth_states connector_oauth_states_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.connector_oauth_states
    ADD CONSTRAINT connector_oauth_states_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: contact_consents contact_consents_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id);


--
-- Name: contact_consents contact_consents_firm_id_contact_id_purpose_grant_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_firm_id_contact_id_purpose_grant_id_fkey FOREIGN KEY (firm_id, contact_id, purpose, grant_id) REFERENCES public.contact_consents(firm_id, contact_id, purpose, id) DEFERRABLE;


--
-- Name: contact_consents contact_consents_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: contact_consents contact_consents_recorded_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_consents
    ADD CONSTRAINT contact_consents_recorded_by_id_fkey FOREIGN KEY (recorded_by_id) REFERENCES public.users(id);


--
-- Name: contact_interactions contact_interactions_firm_id_author_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_author_user_id_fkey FOREIGN KEY (firm_id, author_user_id) REFERENCES public.firm_user(firm_id, user_id);


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_corrects_interacti_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_corrects_interacti_fkey FOREIGN KEY (firm_id, contact_id, corrects_interaction_id) REFERENCES public.contact_interactions(firm_id, contact_id, id) DEFERRABLE;


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id);


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_opportunity_id_fkey FOREIGN KEY (firm_id, contact_id, opportunity_id) REFERENCES public.opportunities(firm_id, contact_id, id) DEFERRABLE;


--
-- Name: contact_interactions contact_interactions_firm_id_contact_id_summary_cleared_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_contact_id_summary_cleared_by_fkey FOREIGN KEY (firm_id, contact_id, summary_cleared_by_id) REFERENCES public.contact_consents(firm_id, contact_id, id) DEFERRABLE;


--
-- Name: contact_interactions contact_interactions_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contact_interactions
    ADD CONSTRAINT contact_interactions_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: contacts contacts_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contacts
    ADD CONSTRAINT contacts_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: court_calendar_years court_calendar_years_court_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_calendar_years
    ADD CONSTRAINT court_calendar_years_court_id_foreign FOREIGN KEY (court_id) REFERENCES public.courts(id) ON DELETE CASCADE;


--
-- Name: court_credentials court_credentials_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials
    ADD CONSTRAINT court_credentials_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: court_credentials court_credentials_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials
    ADD CONSTRAINT court_credentials_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: court_credentials court_credentials_holder_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials
    ADD CONSTRAINT court_credentials_holder_user_id_foreign FOREIGN KEY (holder_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: court_credentials court_credentials_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_credentials
    ADD CONSTRAINT court_credentials_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: court_units court_units_court_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_units
    ADD CONSTRAINT court_units_court_id_foreign FOREIGN KEY (court_id) REFERENCES public.courts(id) ON DELETE CASCADE;


--
-- Name: court_units court_units_parent_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.court_units
    ADD CONSTRAINT court_units_parent_id_foreign FOREIGN KEY (parent_id) REFERENCES public.court_units(id) ON DELETE SET NULL;


--
-- Name: crm_conflict_records crm_conflict_records_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crm_conflict_records
    ADD CONSTRAINT crm_conflict_records_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: crm_funnel_aggregates crm_funnel_aggregates_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.crm_funnel_aggregates
    ADD CONSTRAINT crm_funnel_aggregates_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: data_subject_request_events data_subject_request_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_request_events
    ADD CONSTRAINT data_subject_request_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: data_subject_request_events data_subject_request_events_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_request_events
    ADD CONSTRAINT data_subject_request_events_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: data_subject_request_events data_subject_request_events_request_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_request_events
    ADD CONSTRAINT data_subject_request_events_request_firm_fk FOREIGN KEY (firm_id, request_id) REFERENCES public.data_subject_requests(firm_id, id) ON DELETE CASCADE;


--
-- Name: data_subject_requests data_subject_requests_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: data_subject_requests data_subject_requests_correction_task_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_correction_task_id_fkey FOREIGN KEY (correction_task_id) REFERENCES public.tasks(id) ON DELETE SET NULL;


--
-- Name: data_subject_requests data_subject_requests_created_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: data_subject_requests data_subject_requests_decided_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_decided_by_user_id_fkey FOREIGN KEY (decided_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: data_subject_requests data_subject_requests_export_vault_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_export_vault_document_id_fkey FOREIGN KEY (export_vault_document_id) REFERENCES public.vault_documents(id) ON DELETE SET NULL;


--
-- Name: data_subject_requests data_subject_requests_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: data_subject_requests data_subject_requests_identity_verified_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.data_subject_requests
    ADD CONSTRAINT data_subject_requests_identity_verified_by_user_id_fkey FOREIGN KEY (identity_verified_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: deadline_reviews deadline_reviews_calendar_entry_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews
    ADD CONSTRAINT deadline_reviews_calendar_entry_id_foreign FOREIGN KEY (calendar_entry_id) REFERENCES public.calendar_entries(id) ON DELETE SET NULL;


--
-- Name: deadline_reviews deadline_reviews_deadline_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews
    ADD CONSTRAINT deadline_reviews_deadline_id_foreign FOREIGN KEY (deadline_id) REFERENCES public.deadlines(id) ON DELETE CASCADE;


--
-- Name: deadline_reviews deadline_reviews_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews
    ADD CONSTRAINT deadline_reviews_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: deadline_reviews deadline_reviews_resolved_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadline_reviews
    ADD CONSTRAINT deadline_reviews_resolved_by_id_foreign FOREIGN KEY (resolved_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: deadlines deadlines_assignee_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines
    ADD CONSTRAINT deadlines_assignee_id_foreign FOREIGN KEY (assignee_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: deadlines deadlines_cancelled_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines
    ADD CONSTRAINT deadlines_cancelled_by_id_foreign FOREIGN KEY (cancelled_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: deadlines deadlines_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines
    ADD CONSTRAINT deadlines_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: deadlines deadlines_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.deadlines
    ADD CONSTRAINT deadlines_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: document_clause_versions document_clause_versions_clause_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clause_versions
    ADD CONSTRAINT document_clause_versions_clause_fk FOREIGN KEY (firm_id, clause_id) REFERENCES public.document_clauses(firm_id, id);


--
-- Name: document_clause_versions document_clause_versions_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clause_versions
    ADD CONSTRAINT document_clause_versions_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_clauses document_clauses_current_version_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clauses
    ADD CONSTRAINT document_clauses_current_version_fk FOREIGN KEY (current_version_id) REFERENCES public.document_clause_versions(id) DEFERRABLE INITIALLY DEFERRED;


--
-- Name: document_clauses document_clauses_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_clauses
    ADD CONSTRAINT document_clauses_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_generations document_generations_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_generations
    ADD CONSTRAINT document_generations_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_obligation_alerts document_obligation_alerts_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_alerts
    ADD CONSTRAINT document_obligation_alerts_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: document_obligation_alerts document_obligation_alerts_obligation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_alerts
    ADD CONSTRAINT document_obligation_alerts_obligation_id_fkey FOREIGN KEY (obligation_id) REFERENCES public.document_obligations(id) ON DELETE CASCADE;


--
-- Name: document_obligation_events document_obligation_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_events
    ADD CONSTRAINT document_obligation_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: document_obligation_events document_obligation_events_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_events
    ADD CONSTRAINT document_obligation_events_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: document_obligation_events document_obligation_events_obligation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligation_events
    ADD CONSTRAINT document_obligation_events_obligation_id_fkey FOREIGN KEY (obligation_id) REFERENCES public.document_obligations(id) ON DELETE CASCADE;


--
-- Name: document_obligations document_obligations_case_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_case_firm_fk FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE SET NULL (legal_case_id);


--
-- Name: document_obligations document_obligations_closed_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_closed_by_user_id_fkey FOREIGN KEY (closed_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: document_obligations document_obligations_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: document_obligations document_obligations_created_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: document_obligations document_obligations_document_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_document_firm_fk FOREIGN KEY (firm_id, vault_document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE SET NULL (vault_document_id);


--
-- Name: document_obligations document_obligations_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: document_obligations document_obligations_renewed_from_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_renewed_from_firm_fk FOREIGN KEY (firm_id, renewed_from_id) REFERENCES public.document_obligations(firm_id, id) ON DELETE SET NULL (renewed_from_id);


--
-- Name: document_obligations document_obligations_responsible_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_responsible_user_id_fkey FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: document_obligations document_obligations_updated_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_obligations
    ADD CONSTRAINT document_obligations_updated_by_user_id_fkey FOREIGN KEY (updated_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: document_requirements document_requirements_created_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_created_by_id_fkey FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: document_requirements document_requirements_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: document_requirements document_requirements_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: document_requirements document_requirements_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: document_requirements document_requirements_firm_id_vault_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_firm_id_vault_document_id_fkey FOREIGN KEY (firm_id, vault_document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: document_requirements document_requirements_reviewed_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_requirements
    ADD CONSTRAINT document_requirements_reviewed_by_id_fkey FOREIGN KEY (reviewed_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: document_template_publications document_template_publications_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_publications
    ADD CONSTRAINT document_template_publications_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_template_publications document_template_publications_template_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_publications
    ADD CONSTRAINT document_template_publications_template_fk FOREIGN KEY (firm_id, template_id) REFERENCES public.document_templates(firm_id, id);


--
-- Name: document_template_versions document_template_versions_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_versions
    ADD CONSTRAINT document_template_versions_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_template_versions document_template_versions_template_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_template_versions
    ADD CONSTRAINT document_template_versions_template_fk FOREIGN KEY (firm_id, template_id) REFERENCES public.document_templates(firm_id, id);


--
-- Name: document_templates document_templates_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_templates
    ADD CONSTRAINT document_templates_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: document_templates document_templates_published_version_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_templates
    ADD CONSTRAINT document_templates_published_version_fk FOREIGN KEY (published_version_id) REFERENCES public.document_template_versions(id) DEFERRABLE INITIALLY DEFERRED;


--
-- Name: document_validation_results document_validation_results_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results
    ADD CONSTRAINT document_validation_results_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: document_validation_results document_validation_results_firm_id_requirement_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results
    ADD CONSTRAINT document_validation_results_firm_id_requirement_id_fkey FOREIGN KEY (firm_id, requirement_id) REFERENCES public.document_requirements(firm_id, id) ON DELETE CASCADE;


--
-- Name: document_validation_results document_validation_results_firm_id_vault_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results
    ADD CONSTRAINT document_validation_results_firm_id_vault_document_id_fkey FOREIGN KEY (firm_id, vault_document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: document_validation_results document_validation_results_requested_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.document_validation_results
    ADD CONSTRAINT document_validation_results_requested_by_id_fkey FOREIGN KEY (requested_by_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: domicilio_clients domicilio_clients_authorization_recorded_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_authorization_recorded_by_id_foreign FOREIGN KEY (authorization_recorded_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_clients domicilio_clients_contact_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_contact_id_foreign FOREIGN KEY (contact_id) REFERENCES public.contacts(id) ON DELETE CASCADE;


--
-- Name: domicilio_clients domicilio_clients_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_clients domicilio_clients_dpa_recorded_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_dpa_recorded_by_id_foreign FOREIGN KEY (dpa_recorded_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_clients domicilio_clients_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: domicilio_clients domicilio_clients_representation_recorded_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_clients
    ADD CONSTRAINT domicilio_clients_representation_recorded_by_id_foreign FOREIGN KEY (representation_recorded_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_communications domicilio_communications_deadline_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_deadline_id_foreign FOREIGN KEY (deadline_id) REFERENCES public.deadlines(id) ON DELETE SET NULL;


--
-- Name: domicilio_communications domicilio_communications_djen_publication_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_djen_publication_id_foreign FOREIGN KEY (djen_publication_id) REFERENCES public.publications(id) ON DELETE SET NULL;


--
-- Name: domicilio_communications domicilio_communications_domicilio_client_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_domicilio_client_id_foreign FOREIGN KEY (domicilio_client_id) REFERENCES public.domicilio_clients(id) ON DELETE CASCADE;


--
-- Name: domicilio_communications domicilio_communications_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: domicilio_communications domicilio_communications_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE SET NULL;


--
-- Name: domicilio_communications domicilio_communications_opened_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_opened_by_id_foreign FOREIGN KEY (opened_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_communications domicilio_communications_task_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_communications
    ADD CONSTRAINT domicilio_communications_task_id_foreign FOREIGN KEY (task_id) REFERENCES public.tasks(id) ON DELETE SET NULL;


--
-- Name: domicilio_credentials domicilio_credentials_domicilio_client_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials
    ADD CONSTRAINT domicilio_credentials_domicilio_client_id_foreign FOREIGN KEY (domicilio_client_id) REFERENCES public.domicilio_clients(id) ON DELETE CASCADE;


--
-- Name: domicilio_credentials domicilio_credentials_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials
    ADD CONSTRAINT domicilio_credentials_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: domicilio_credentials domicilio_credentials_set_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_credentials
    ADD CONSTRAINT domicilio_credentials_set_by_id_foreign FOREIGN KEY (set_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_openings domicilio_openings_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_openings
    ADD CONSTRAINT domicilio_openings_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: domicilio_representatives domicilio_representatives_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: domicilio_representatives domicilio_representatives_domicilio_client_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_domicilio_client_id_foreign FOREIGN KEY (domicilio_client_id) REFERENCES public.domicilio_clients(id) ON DELETE CASCADE;


--
-- Name: domicilio_representatives domicilio_representatives_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: domicilio_representatives domicilio_representatives_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.domicilio_representatives
    ADD CONSTRAINT domicilio_representatives_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: economic_indices economic_indices_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.economic_indices
    ADD CONSTRAINT economic_indices_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: expert_examinations expert_examinations_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations
    ADD CONSTRAINT expert_examinations_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: expert_examinations expert_examinations_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations
    ADD CONSTRAINT expert_examinations_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: expert_examinations expert_examinations_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations
    ADD CONSTRAINT expert_examinations_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: expert_examinations expert_examinations_responsible_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.expert_examinations
    ADD CONSTRAINT expert_examinations_responsible_user_id_foreign FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: export_logs export_logs_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.export_logs
    ADD CONSTRAINT export_logs_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: export_logs export_logs_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.export_logs
    ADD CONSTRAINT export_logs_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: fee_retention_authorizations fee_retention_authorizations_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: fee_retention_authorizations fee_retention_authorizations_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: fee_retention_authorizations fee_retention_authorizations_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: fee_retention_authorizations fee_retention_authorizations_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fee_retention_authorizations
    ADD CONSTRAINT fee_retention_authorizations_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: filing_proofs filing_proofs_deadline_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs
    ADD CONSTRAINT filing_proofs_deadline_id_foreign FOREIGN KEY (deadline_id) REFERENCES public.deadlines(id) ON DELETE CASCADE;


--
-- Name: filing_proofs filing_proofs_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs
    ADD CONSTRAINT filing_proofs_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: filing_proofs filing_proofs_reviewed_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs
    ADD CONSTRAINT filing_proofs_reviewed_by_id_foreign FOREIGN KEY (reviewed_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: filing_proofs filing_proofs_uploaded_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.filing_proofs
    ADD CONSTRAINT filing_proofs_uploaded_by_id_foreign FOREIGN KEY (uploaded_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: finance_accounts finance_accounts_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_accounts
    ADD CONSTRAINT finance_accounts_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: finance_budget_lines finance_budget_lines_firm_id_budget_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines
    ADD CONSTRAINT finance_budget_lines_firm_id_budget_id_fkey FOREIGN KEY (firm_id, budget_id) REFERENCES public.finance_budgets(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_budget_lines finance_budget_lines_firm_id_category_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budget_lines
    ADD CONSTRAINT finance_budget_lines_firm_id_category_id_fkey FOREIGN KEY (firm_id, category_id) REFERENCES public.finance_categories(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_budgets finance_budgets_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets
    ADD CONSTRAINT finance_budgets_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_budgets finance_budgets_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_budgets
    ADD CONSTRAINT finance_budgets_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: finance_categories finance_categories_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_categories
    ADD CONSTRAINT finance_categories_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: finance_charge_settlements finance_charge_settlements_firm_id_charge_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charge_settlements
    ADD CONSTRAINT finance_charge_settlements_firm_id_charge_id_fkey FOREIGN KEY (firm_id, charge_id) REFERENCES public.finance_charges(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_charge_settlements finance_charge_settlements_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charge_settlements
    ADD CONSTRAINT finance_charge_settlements_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_charges finance_charges_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: finance_charges finance_charges_firm_id_connection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_firm_id_connection_id_fkey FOREIGN KEY (firm_id, connection_id) REFERENCES public.payment_provider_connections(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_charges finance_charges_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_charges
    ADD CONSTRAINT finance_charges_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_contact_documents finance_contact_documents_firm_contact_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_contact_documents
    ADD CONSTRAINT finance_contact_documents_firm_contact_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: finance_contact_documents finance_contact_documents_firm_id_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_contact_documents
    ADD CONSTRAINT finance_contact_documents_firm_id_updated_by_fkey FOREIGN KEY (firm_id, updated_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entries finance_entries_firm_id_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_account_id_fkey FOREIGN KEY (firm_id, account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entries finance_entries_firm_id_category_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_category_id_fkey FOREIGN KEY (firm_id, category_id) REFERENCES public.finance_categories(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entries finance_entries_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entries finance_entries_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: finance_entries finance_entries_firm_id_reverses_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entries
    ADD CONSTRAINT finance_entries_firm_id_reverses_entry_id_fkey FOREIGN KEY (firm_id, reverses_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entry_links finance_entry_links_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entry_links
    ADD CONSTRAINT finance_entry_links_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_entry_links finance_entry_links_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entry_links
    ADD CONSTRAINT finance_entry_links_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE CASCADE;


--
-- Name: finance_entry_links finance_entry_links_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entry_links
    ADD CONSTRAINT finance_entry_links_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: finance_entry_links finance_entry_links_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_entry_links
    ADD CONSTRAINT finance_entry_links_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_charges finance_title_charges_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_charges
    ADD CONSTRAINT finance_title_charges_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_links finance_title_links_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_links
    ADD CONSTRAINT finance_title_links_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_links finance_title_links_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_links
    ADD CONSTRAINT finance_title_links_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_links finance_title_links_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_links
    ADD CONSTRAINT finance_title_links_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_settlements finance_title_settlements_firm_id_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_firm_id_entry_id_fkey FOREIGN KEY (firm_id, entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_settlements finance_title_settlements_firm_id_reversed_by_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_firm_id_reversed_by_entry_id_fkey FOREIGN KEY (firm_id, reversed_by_entry_id) REFERENCES public.finance_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_title_settlements finance_title_settlements_firm_id_title_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_title_settlements
    ADD CONSTRAINT finance_title_settlements_firm_id_title_id_fkey FOREIGN KEY (firm_id, title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_titles finance_titles_firm_id_category_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_firm_id_category_id_fkey FOREIGN KEY (firm_id, category_id) REFERENCES public.finance_categories(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_titles finance_titles_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_titles finance_titles_firm_id_default_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_firm_id_default_account_id_fkey FOREIGN KEY (firm_id, default_account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: finance_titles finance_titles_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.finance_titles
    ADD CONSTRAINT finance_titles_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: firm_memories firm_memories_approved_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_approved_by_id_fkey FOREIGN KEY (approved_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_memories firm_memories_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: firm_memories firm_memories_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_legal_case_id_fkey FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE SET NULL;


--
-- Name: firm_memories firm_memories_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_memories
    ADD CONSTRAINT firm_memories_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_security_policies firm_security_policies_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_security_policies
    ADD CONSTRAINT firm_security_policies_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: firm_site_themes firm_site_themes_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_site_themes
    ADD CONSTRAINT firm_site_themes_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: firm_site_themes firm_site_themes_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_site_themes
    ADD CONSTRAINT firm_site_themes_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_tax_profiles firm_tax_profiles_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_tax_profiles
    ADD CONSTRAINT firm_tax_profiles_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: firm_tax_profiles firm_tax_profiles_updated_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_tax_profiles
    ADD CONSTRAINT firm_tax_profiles_updated_by_user_id_fkey FOREIGN KEY (updated_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_user firm_user_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: firm_user firm_user_firm_id_supervisor_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_firm_id_supervisor_membership_id_fkey FOREIGN KEY (firm_id, supervisor_membership_id) REFERENCES public.firm_user(firm_id, id) ON DELETE SET NULL (supervisor_membership_id);


--
-- Name: firm_user firm_user_invited_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_invited_by_user_id_fkey FOREIGN KEY (invited_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_user_practice_areas firm_user_practice_areas_firm_id_firm_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user_practice_areas
    ADD CONSTRAINT firm_user_practice_areas_firm_id_firm_user_id_fkey FOREIGN KEY (firm_id, firm_user_id) REFERENCES public.firm_user(firm_id, id) ON DELETE CASCADE;


--
-- Name: firm_user_practice_areas firm_user_practice_areas_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user_practice_areas
    ADD CONSTRAINT firm_user_practice_areas_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: firm_user firm_user_profile_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_profile_id_foreign FOREIGN KEY (profile_id) REFERENCES public.profiles(id) ON DELETE RESTRICT;


--
-- Name: firm_user firm_user_profile_id_profile_name_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_profile_id_profile_name_fkey FOREIGN KEY (profile_id, profile_name) REFERENCES public.profiles(id, name);


--
-- Name: firm_user firm_user_rate_band_same_firm; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_rate_band_same_firm FOREIGN KEY (firm_id, rate_band_id) REFERENCES public.rate_bands(firm_id, id) ON DELETE RESTRICT;


--
-- Name: firm_user firm_user_suspended_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_suspended_by_user_id_fkey FOREIGN KEY (suspended_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: firm_user firm_user_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firm_user
    ADD CONSTRAINT firm_user_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: firms firms_finance_tax_proceeding_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.firms
    ADD CONSTRAINT firms_finance_tax_proceeding_updated_by_fkey FOREIGN KEY (finance_tax_proceeding_updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: follow_ups follow_ups_firm_id_cancelled_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_cancelled_by_id_fkey FOREIGN KEY (firm_id, cancelled_by_id) REFERENCES public.firm_user(firm_id, user_id);


--
-- Name: follow_ups follow_ups_firm_id_contact_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_contact_id_opportunity_id_fkey FOREIGN KEY (firm_id, contact_id, opportunity_id) REFERENCES public.opportunities(firm_id, contact_id, id) DEFERRABLE;


--
-- Name: follow_ups follow_ups_firm_id_done_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_done_by_id_fkey FOREIGN KEY (firm_id, done_by_id) REFERENCES public.firm_user(firm_id, user_id);


--
-- Name: follow_ups follow_ups_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: follow_ups follow_ups_firm_id_responsible_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.follow_ups
    ADD CONSTRAINT follow_ups_firm_id_responsible_member_id_fkey FOREIGN KEY (firm_id, responsible_member_id) REFERENCES public.firm_user(firm_id, id) ON DELETE SET NULL (responsible_member_id);


--
-- Name: funnel_stages funnel_stages_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.funnel_stages
    ADD CONSTRAINT funnel_stages_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: hearings hearings_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings
    ADD CONSTRAINT hearings_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: hearings hearings_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings
    ADD CONSTRAINT hearings_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: hearings hearings_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings
    ADD CONSTRAINT hearings_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: hearings hearings_responsible_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hearings
    ADD CONSTRAINT hearings_responsible_user_id_foreign FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: in_app_notifications in_app_notifications_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.in_app_notifications
    ADD CONSTRAINT in_app_notifications_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: in_app_notifications in_app_notifications_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.in_app_notifications
    ADD CONSTRAINT in_app_notifications_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: intake_checklist_items intake_checklist_items_firm_id_checklist_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_items
    ADD CONSTRAINT intake_checklist_items_firm_id_checklist_id_fkey FOREIGN KEY (firm_id, checklist_id) REFERENCES public.intake_checklists(firm_id, id) ON DELETE CASCADE;


--
-- Name: intake_checklist_items intake_checklist_items_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_items
    ADD CONSTRAINT intake_checklist_items_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: intake_checklist_items intake_checklist_items_firm_id_status_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_items
    ADD CONSTRAINT intake_checklist_items_firm_id_status_member_id_fkey FOREIGN KEY (firm_id, status_member_id) REFERENCES public.firm_user(firm_id, id);


--
-- Name: intake_checklist_templates intake_checklist_templates_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklist_templates
    ADD CONSTRAINT intake_checklist_templates_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: intake_checklists intake_checklists_firm_id_contact_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklists
    ADD CONSTRAINT intake_checklists_firm_id_contact_id_opportunity_id_fkey FOREIGN KEY (firm_id, contact_id, opportunity_id) REFERENCES public.opportunities(firm_id, contact_id, id) ON DELETE CASCADE DEFERRABLE;


--
-- Name: intake_checklists intake_checklists_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklists
    ADD CONSTRAINT intake_checklists_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: intake_checklists intake_checklists_firm_id_template_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.intake_checklists
    ADD CONSTRAINT intake_checklists_firm_id_template_id_fkey FOREIGN KEY (firm_id, template_id) REFERENCES public.intake_checklist_templates(firm_id, id);


--
-- Name: invoice_items invoice_items_case_expense_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_case_expense_fk FOREIGN KEY (firm_id, case_expense_id) REFERENCES public.case_expenses(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoice_items invoice_items_firm_id_invoice_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_firm_id_invoice_id_fkey FOREIGN KEY (firm_id, invoice_id) REFERENCES public.invoices(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoice_items invoice_items_firm_id_time_entry_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoice_items
    ADD CONSTRAINT invoice_items_firm_id_time_entry_id_fkey FOREIGN KEY (firm_id, time_entry_id) REFERENCES public.time_entries(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoices invoices_expense_receivable_title_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_expense_receivable_title_fk FOREIGN KEY (firm_id, expense_receivable_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoices invoices_firm_id_client_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_firm_id_client_contact_id_fkey FOREIGN KEY (firm_id, client_contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoices invoices_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: invoices invoices_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: invoices invoices_receivable_title_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_receivable_title_fk FOREIGN KEY (firm_id, receivable_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: legal_cases legal_cases_contact_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_contact_id_foreign FOREIGN KEY (contact_id) REFERENCES public.contacts(id) ON DELETE SET NULL;


--
-- Name: legal_cases legal_cases_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: legal_cases legal_cases_responsible_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_responsible_user_id_foreign FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: legal_cases legal_cases_secrecy_lifted_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.legal_cases
    ADD CONSTRAINT legal_cases_secrecy_lifted_by_user_id_fkey FOREIGN KEY (secrecy_lifted_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: lgpd_governance_records lgpd_governance_records_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records
    ADD CONSTRAINT lgpd_governance_records_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: lgpd_governance_records lgpd_governance_records_reviewed_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records
    ADD CONSTRAINT lgpd_governance_records_reviewed_by_user_id_fkey FOREIGN KEY (reviewed_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: lgpd_governance_records lgpd_governance_records_ripd_vault_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lgpd_governance_records
    ADD CONSTRAINT lgpd_governance_records_ripd_vault_document_id_fkey FOREIGN KEY (ripd_vault_document_id) REFERENCES public.vault_documents(id) ON DELETE SET NULL;


--
-- Name: member_oab_registrations member_oab_registrations_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.member_oab_registrations
    ADD CONSTRAINT member_oab_registrations_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: member_oab_registrations member_oab_registrations_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.member_oab_registrations
    ADD CONSTRAINT member_oab_registrations_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: opportunities opportunities_firm_id_assistant_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_assistant_membership_id_fkey FOREIGN KEY (firm_id, assistant_membership_id) REFERENCES public.firm_user(firm_id, id) ON DELETE SET NULL (assistant_membership_id);


--
-- Name: opportunities opportunities_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id);


--
-- Name: opportunities opportunities_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: opportunities opportunities_firm_id_responsible_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_responsible_member_id_fkey FOREIGN KEY (firm_id, responsible_member_id) REFERENCES public.firm_user(firm_id, id) ON DELETE SET NULL (responsible_member_id);


--
-- Name: opportunities opportunities_firm_id_stage_id_status_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunities
    ADD CONSTRAINT opportunities_firm_id_stage_id_status_fkey FOREIGN KEY (firm_id, stage_id, status) REFERENCES public.funnel_stages(firm_id, id, kind);


--
-- Name: opportunity_opposing_parties opportunity_opposing_parties_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunity_opposing_parties
    ADD CONSTRAINT opportunity_opposing_parties_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: opportunity_opposing_parties opportunity_opposing_parties_firm_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.opportunity_opposing_parties
    ADD CONSTRAINT opportunity_opposing_parties_firm_id_opportunity_id_fkey FOREIGN KEY (firm_id, opportunity_id) REFERENCES public.opportunities(firm_id, id) ON DELETE CASCADE;


--
-- Name: payment_event_tasks payment_event_tasks_firm_id_charge_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_event_tasks
    ADD CONSTRAINT payment_event_tasks_firm_id_charge_id_fkey FOREIGN KEY (firm_id, charge_id) REFERENCES public.finance_charges(firm_id, id) ON DELETE RESTRICT;


--
-- Name: payment_event_tasks payment_event_tasks_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_event_tasks
    ADD CONSTRAINT payment_event_tasks_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: payment_provider_connections payment_provider_connections_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: payment_provider_connections payment_provider_connections_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: payment_provider_connections payment_provider_connections_firm_id_settlement_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_provider_connections
    ADD CONSTRAINT payment_provider_connections_firm_id_settlement_account_id_fkey FOREIGN KEY (firm_id, settlement_account_id) REFERENCES public.finance_accounts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: payment_secret_reveals payment_secret_reveals_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_secret_reveals
    ADD CONSTRAINT payment_secret_reveals_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: payment_secret_reveals payment_secret_reveals_firm_id_connection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_secret_reveals
    ADD CONSTRAINT payment_secret_reveals_firm_id_connection_id_fkey FOREIGN KEY (firm_id, connection_id) REFERENCES public.payment_provider_connections(firm_id, id) ON DELETE CASCADE;


--
-- Name: payment_secret_reveals payment_secret_reveals_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_secret_reveals
    ADD CONSTRAINT payment_secret_reveals_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: payment_webhook_inbox payment_webhook_inbox_charge_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_webhook_inbox
    ADD CONSTRAINT payment_webhook_inbox_charge_fk FOREIGN KEY (firm_id, charge_id) REFERENCES public.finance_charges(firm_id, id) ON DELETE RESTRICT;


--
-- Name: payment_webhook_inbox payment_webhook_inbox_firm_id_connection_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_webhook_inbox
    ADD CONSTRAINT payment_webhook_inbox_firm_id_connection_id_fkey FOREIGN KEY (firm_id, connection_id) REFERENCES public.payment_provider_connections(firm_id, id) ON DELETE RESTRICT;


--
-- Name: portal_accesses portal_accesses_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses
    ADD CONSTRAINT portal_accesses_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: portal_accesses portal_accesses_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses
    ADD CONSTRAINT portal_accesses_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: portal_accesses portal_accesses_invited_by_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_accesses
    ADD CONSTRAINT portal_accesses_invited_by_fk FOREIGN KEY (invited_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: portal_audit_logs portal_audit_logs_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_audit_logs
    ADD CONSTRAINT portal_audit_logs_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: portal_login_tokens portal_login_tokens_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_login_tokens
    ADD CONSTRAINT portal_login_tokens_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: portal_login_tokens portal_login_tokens_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_login_tokens
    ADD CONSTRAINT portal_login_tokens_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: portal_sessions portal_sessions_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_sessions
    ADD CONSTRAINT portal_sessions_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE CASCADE;


--
-- Name: portal_sessions portal_sessions_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.portal_sessions
    ADD CONSTRAINT portal_sessions_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: process_monitors process_monitors_case_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_case_firm_fk FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE CASCADE;


--
-- Name: process_monitors process_monitors_created_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: process_monitors process_monitors_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_monitors
    ADD CONSTRAINT process_monitors_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: process_movements process_movements_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: process_movements process_movements_monitor_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_monitor_fk FOREIGN KEY (firm_id, monitor_id) REFERENCES public.process_monitors(firm_id, id) ON DELETE CASCADE;


--
-- Name: process_movements process_movements_read_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_read_by_user_id_fkey FOREIGN KEY (read_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: process_movements process_movements_triaged_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.process_movements
    ADD CONSTRAINT process_movements_triaged_by_user_id_fkey FOREIGN KEY (triaged_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: profile_permission profile_permission_permission_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profile_permission
    ADD CONSTRAINT profile_permission_permission_id_foreign FOREIGN KEY (permission_id) REFERENCES public.permissions(id) ON DELETE CASCADE;


--
-- Name: profile_permission profile_permission_profile_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.profile_permission
    ADD CONSTRAINT profile_permission_profile_id_foreign FOREIGN KEY (profile_id) REFERENCES public.profiles(id) ON DELETE CASCADE;


--
-- Name: proposal_templates proposal_templates_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposal_templates
    ADD CONSTRAINT proposal_templates_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: proposals proposals_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: proposals proposals_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: proposals proposals_firm_id_opportunity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_firm_id_opportunity_id_fkey FOREIGN KEY (firm_id, opportunity_id) REFERENCES public.opportunities(firm_id, id) ON DELETE CASCADE;


--
-- Name: proposals proposals_firm_id_opportunity_id_series_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.proposals
    ADD CONSTRAINT proposals_firm_id_opportunity_id_series_id_fkey FOREIGN KEY (firm_id, opportunity_id, series_id) REFERENCES public.proposals(firm_id, opportunity_id, id) ON DELETE CASCADE;


--
-- Name: publication_deadlines publication_deadlines_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: publication_deadlines publication_deadlines_deadline_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_deadline_id_foreign FOREIGN KEY (deadline_id) REFERENCES public.deadlines(id) ON DELETE CASCADE;


--
-- Name: publication_deadlines publication_deadlines_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: publication_deadlines publication_deadlines_publication_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_deadlines
    ADD CONSTRAINT publication_deadlines_publication_id_foreign FOREIGN KEY (publication_id) REFERENCES public.publications(id) ON DELETE CASCADE;


--
-- Name: publication_import_runs publication_import_runs_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_import_runs
    ADD CONSTRAINT publication_import_runs_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: publication_reviews publication_reviews_deadline_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews
    ADD CONSTRAINT publication_reviews_deadline_id_foreign FOREIGN KEY (deadline_id) REFERENCES public.deadlines(id) ON DELETE CASCADE;


--
-- Name: publication_reviews publication_reviews_decided_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews
    ADD CONSTRAINT publication_reviews_decided_by_id_foreign FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: publication_reviews publication_reviews_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews
    ADD CONSTRAINT publication_reviews_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: publication_reviews publication_reviews_publication_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_reviews
    ADD CONSTRAINT publication_reviews_publication_id_foreign FOREIGN KEY (publication_id) REFERENCES public.publications(id) ON DELETE CASCADE;


--
-- Name: publication_revisions publication_revisions_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_revisions
    ADD CONSTRAINT publication_revisions_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: publication_revisions publication_revisions_publication_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publication_revisions
    ADD CONSTRAINT publication_revisions_publication_id_foreign FOREIGN KEY (publication_id) REFERENCES public.publications(id) ON DELETE CASCADE;


--
-- Name: publications publications_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: publications publications_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE SET NULL;


--
-- Name: publications publications_matched_by_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_matched_by_user_id_foreign FOREIGN KEY (matched_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: publications publications_portal_summary_approved_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_portal_summary_approved_by_id_fkey FOREIGN KEY (portal_summary_approved_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: publications publications_suggested_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.publications
    ADD CONSTRAINT publications_suggested_user_id_foreign FOREIGN KEY (suggested_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: rag_chunks rag_chunks_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rag_chunks
    ADD CONSTRAINT rag_chunks_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: rate_bands rate_bands_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_bands
    ADD CONSTRAINT rate_bands_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: sealed_case_views sealed_case_views_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sealed_case_views
    ADD CONSTRAINT sealed_case_views_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- Name: seccional_fee_minimums seccional_fee_minimums_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.seccional_fee_minimums
    ADD CONSTRAINT seccional_fee_minimums_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: security_incident_events security_incident_events_incident_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incident_events
    ADD CONSTRAINT security_incident_events_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.security_incidents(id) ON DELETE CASCADE;


--
-- Name: security_incidents security_incidents_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incidents
    ADD CONSTRAINT security_incidents_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: security_incidents security_incidents_reported_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.security_incidents
    ADD CONSTRAINT security_incidents_reported_by_user_id_fkey FOREIGN KEY (reported_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: signature_events signature_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_events
    ADD CONSTRAINT signature_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: signature_events signature_events_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_events
    ADD CONSTRAINT signature_events_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: signature_events signature_events_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_events
    ADD CONSTRAINT signature_events_request_id_fkey FOREIGN KEY (request_id) REFERENCES public.signature_requests(id) ON DELETE CASCADE;


--
-- Name: signature_requests signature_requests_cancelled_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_cancelled_by_user_id_fkey FOREIGN KEY (cancelled_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: signature_requests signature_requests_created_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: signature_requests signature_requests_document_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_document_firm_fk FOREIGN KEY (firm_id, vault_document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE SET NULL (vault_document_id);


--
-- Name: signature_requests signature_requests_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: signature_requests signature_requests_sent_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_requests
    ADD CONSTRAINT signature_requests_sent_by_user_id_fkey FOREIGN KEY (sent_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: signature_signers signature_signers_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers
    ADD CONSTRAINT signature_signers_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: signature_signers signature_signers_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers
    ADD CONSTRAINT signature_signers_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: signature_signers signature_signers_request_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.signature_signers
    ADD CONSTRAINT signature_signers_request_fk FOREIGN KEY (firm_id, request_id) REFERENCES public.signature_requests(firm_id, id) ON DELETE CASCADE;


--
-- Name: sod_overrides sod_overrides_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sod_overrides
    ADD CONSTRAINT sod_overrides_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: sod_overrides sod_overrides_relaxed_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sod_overrides
    ADD CONSTRAINT sod_overrides_relaxed_by_user_id_fkey FOREIGN KEY (relaxed_by_user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: sod_overrides sod_overrides_revoked_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sod_overrides
    ADD CONSTRAINT sod_overrides_revoked_by_user_id_fkey FOREIGN KEY (revoked_by_user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: stagnation_alerts stagnation_alerts_dismissed_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts
    ADD CONSTRAINT stagnation_alerts_dismissed_by_id_foreign FOREIGN KEY (dismissed_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: stagnation_alerts stagnation_alerts_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts
    ADD CONSTRAINT stagnation_alerts_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: stagnation_alerts stagnation_alerts_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts
    ADD CONSTRAINT stagnation_alerts_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE CASCADE;


--
-- Name: stagnation_alerts stagnation_alerts_responsible_user_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_alerts
    ADD CONSTRAINT stagnation_alerts_responsible_user_id_foreign FOREIGN KEY (responsible_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: stagnation_rules stagnation_rules_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.stagnation_rules
    ADD CONSTRAINT stagnation_rules_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: sucumbencia_split_agreements sucumbencia_split_agreements_firm_id_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements
    ADD CONSTRAINT sucumbencia_split_agreements_firm_id_created_by_fkey FOREIGN KEY (firm_id, created_by) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: sucumbencia_split_agreements sucumbencia_split_agreements_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements
    ADD CONSTRAINT sucumbencia_split_agreements_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: sucumbencia_split_agreements sucumbencia_split_agreements_firm_id_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sucumbencia_split_agreements
    ADD CONSTRAINT sucumbencia_split_agreements_firm_id_member_id_fkey FOREIGN KEY (firm_id, member_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: tasks tasks_assignee_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_assignee_id_foreign FOREIGN KEY (assignee_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: tasks tasks_collection_title_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_collection_title_fk FOREIGN KEY (firm_id, collection_title_id) REFERENCES public.finance_titles(firm_id, id) ON DELETE RESTRICT;


--
-- Name: tasks tasks_created_by_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: tasks tasks_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: tasks tasks_legal_case_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tasks
    ADD CONSTRAINT tasks_legal_case_id_foreign FOREIGN KEY (legal_case_id) REFERENCES public.legal_cases(id) ON DELETE SET NULL;


--
-- Name: tax_period_confirmations tax_period_confirmations_confirmed_by_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_period_confirmations
    ADD CONSTRAINT tax_period_confirmations_confirmed_by_user_id_fkey FOREIGN KEY (confirmed_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: tax_period_confirmations tax_period_confirmations_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_period_confirmations
    ADD CONSTRAINT tax_period_confirmations_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: time_entries time_entries_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: time_entries time_entries_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: time_entries time_entries_firm_id_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_firm_id_membership_id_fkey FOREIGN KEY (firm_id, membership_id) REFERENCES public.firm_user(firm_id, id) ON DELETE RESTRICT;


--
-- Name: time_entries time_entries_invoice_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.time_entries
    ADD CONSTRAINT time_entries_invoice_fk FOREIGN KEY (firm_id, invoice_id) REFERENCES public.invoices(firm_id, id) ON DELETE RESTRICT;


--
-- Name: user_two_factor user_two_factor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_two_factor
    ADD CONSTRAINT user_two_factor_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: vault_access_logs vault_access_logs_firm_id_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_access_logs
    ADD CONSTRAINT vault_access_logs_firm_id_document_id_fkey FOREIGN KEY (firm_id, document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_disposal_request_items vault_disposal_request_items_firm_id_disposal_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_request_items
    ADD CONSTRAINT vault_disposal_request_items_firm_id_disposal_request_id_fkey FOREIGN KEY (firm_id, disposal_request_id) REFERENCES public.vault_disposal_requests(firm_id, id) ON DELETE CASCADE;


--
-- Name: vault_disposal_request_items vault_disposal_request_items_firm_id_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_request_items
    ADD CONSTRAINT vault_disposal_request_items_firm_id_document_id_fkey FOREIGN KEY (firm_id, document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_disposal_requests vault_disposal_requests_decided_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests
    ADD CONSTRAINT vault_disposal_requests_decided_by_id_fkey FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: vault_disposal_requests vault_disposal_requests_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests
    ADD CONSTRAINT vault_disposal_requests_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: vault_disposal_requests vault_disposal_requests_requested_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_requests
    ADD CONSTRAINT vault_disposal_requests_requested_by_id_fkey FOREIGN KEY (requested_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: vault_disposal_terms vault_disposal_terms_firm_id_disposal_request_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_terms
    ADD CONSTRAINT vault_disposal_terms_firm_id_disposal_request_id_fkey FOREIGN KEY (firm_id, disposal_request_id) REFERENCES public.vault_disposal_requests(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_disposal_terms vault_disposal_terms_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_disposal_terms
    ADD CONSTRAINT vault_disposal_terms_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: vault_document_lifecycle_logs vault_document_lifecycle_logs_firm_id_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_lifecycle_logs
    ADD CONSTRAINT vault_document_lifecycle_logs_firm_id_document_id_fkey FOREIGN KEY (firm_id, document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_document_versions vault_document_versions_firm_id_document_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions
    ADD CONSTRAINT vault_document_versions_firm_id_document_id_fkey FOREIGN KEY (firm_id, document_id) REFERENCES public.vault_documents(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_document_versions vault_document_versions_restored_from_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_document_versions
    ADD CONSTRAINT vault_document_versions_restored_from_version_id_fkey FOREIGN KEY (restored_from_version_id) REFERENCES public.vault_document_versions(id) ON DELETE SET NULL;


--
-- Name: vault_documents vault_documents_firm_id_contact_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_contact_id_fkey FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_documents vault_documents_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE RESTRICT;


--
-- Name: vault_documents vault_documents_firm_id_legal_case_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_legal_case_id_fkey FOREIGN KEY (firm_id, legal_case_id) REFERENCES public.legal_cases(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_documents vault_documents_firm_id_source_filing_proof_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_documents
    ADD CONSTRAINT vault_documents_firm_id_source_filing_proof_id_fkey FOREIGN KEY (firm_id, source_filing_proof_id) REFERENCES public.filing_proofs(firm_id, id) ON DELETE RESTRICT;


--
-- Name: vault_retention_policies vault_retention_policies_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_retention_policies
    ADD CONSTRAINT vault_retention_policies_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: vault_retention_policies vault_retention_policies_updated_by_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vault_retention_policies
    ADD CONSTRAINT vault_retention_policies_updated_by_id_fkey FOREIGN KEY (updated_by_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: whatsapp_connections whatsapp_connections_configured_by_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_configured_by_fk FOREIGN KEY (configured_by_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: whatsapp_connections whatsapp_connections_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: whatsapp_hourly_turn_caps whatsapp_hourly_turn_caps_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_hourly_turn_caps
    ADD CONSTRAINT whatsapp_hourly_turn_caps_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: whatsapp_messages whatsapp_messages_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: whatsapp_messages whatsapp_messages_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: whatsapp_messages whatsapp_messages_sender_user_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_sender_user_fk FOREIGN KEY (sender_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: whatsapp_messages whatsapp_messages_thread_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_messages
    ADD CONSTRAINT whatsapp_messages_thread_fk FOREIGN KEY (thread_id) REFERENCES public.whatsapp_threads(id) ON DELETE CASCADE;


--
-- Name: whatsapp_threads whatsapp_threads_contact_firm_fk; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_threads
    ADD CONSTRAINT whatsapp_threads_contact_firm_fk FOREIGN KEY (firm_id, contact_id) REFERENCES public.contacts(firm_id, id) ON DELETE SET NULL (contact_id);


--
-- Name: whatsapp_threads whatsapp_threads_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_threads
    ADD CONSTRAINT whatsapp_threads_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- Name: whatsapp_webhook_events whatsapp_webhook_events_firm_id_foreign; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.whatsapp_webhook_events
    ADD CONSTRAINT whatsapp_webhook_events_firm_id_foreign FOREIGN KEY (firm_id) REFERENCES public.firms(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--


