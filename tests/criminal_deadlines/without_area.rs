//! The kind of count against the area of the case (#519): what the page warns about, and the civil counts in cases whose
//! area nobody filled in, which may be criminal ones.

use laravel::model::update;

use super::*;

async fn no_area(w: &World, number: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Sem área",
        case_number: Some(number.to_string()),
        practice_area: None,
    })
    .await
}

fn message(calculation: &Value) -> String {
    let warnings = calculation["warnings"].as_array().expect("warnings");
    let found = warnings.iter().find(|warning| warning["code"] == "kind_against_area");
    found.map(|w| w["message"].to_string()).unwrap_or_default()
}

#[laravel::test]
async fn the_warning_is_true_for_each_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let unknown = no_area(&w, NUMBER).await?;
    let family = case_of(&w.firm, "direito-de-familia-e-sucessoes").await?;
    let shown =
        async |case: &LegalCase, count| message(&preview(&app, &w.admin, &facts(case, "2027-02-01", count)).await);

    assert!(shown(&w.criminal, CIVIL).await.contains("pode ser anterior"));
    assert!(shown(&unknown, CIVIL).await.contains("sem área de atuação"));
    assert_eq!(
        shown(&unknown, CRIMINAL).await,
        "",
        "the criminal count is the earlier one"
    );
    // The procedures of the ECA count calendar days too (art. 152 §2º).
    assert!(shown(&family, CRIMINAL).await.contains("Art. 152, § 2º"));
    assert_eq!(shown(&family, CIVIL).await, "");

    // Counted back from a hearing, calendar days give a later date and not an earlier one.
    let back = and(
        facts(&w.criminal, "2027-02-17", CIVIL),
        "trigger_kind",
        "backward_from_event",
    );
    let warning = message(&preview(&app, &w.admin, &back).await);
    assert!(
        warning.contains("para trás") && !warning.contains("anterior"),
        "{warning}"
    );
    Ok(())
}

/// The labour courts have no criminal cases, so a case there is not asked about.
#[laravel::test]
async fn civil_counts_without_an_area_have_their_own_list(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let unknown = no_area(&w, NUMBER).await?;
    let labour = no_area(&w, "0001234-41.2026.5.02.0001").await?;
    let civil = save(&app, &w.admin, facts(&unknown, "2027-02-01", CIVIL)).await?;
    save(&app, &w.admin, facts(&labour, "2027-02-01", CIVIL)).await?;
    save(&app, &w.admin, facts(&unknown, "2027-02-01", CRIMINAL)).await?;

    let list = async |user: &User| app.get("/erp/juridico/prazos").acting_as(user).await;
    list(&w.admin)
        .await
        .assert_inertia()
        .has_count("civil_in_criminal", 0)
        .equals("civil_without_area.total", 1)
        .equals("civil_without_area.can_edit_cases", true)
        .equals("civil_without_area.nearest.0.id", civil.id)
        .equals("civil_without_area.nearest.0.legal_case_id", unknown.id);
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    list(&reader)
        .await
        .assert_inertia()
        .equals("civil_without_area.total", 1)
        .equals("civil_without_area.can_edit_cases", false);

    assert_filled_in_or_sealed(&app, &w, unknown, &reader).await
}

/// With its area the case goes to the list of criminal cases; sealed, it is in neither.
async fn assert_filled_in_or_sealed(
    app: &Application,
    w: &World,
    mut case: LegalCase,
    reader: &User,
) -> laravel::Result<()> {
    let expect = async |user: &User, criminal: usize| {
        app.get("/erp/juridico/prazos")
            .acting_as(user)
            .await
            .assert_inertia()
            .has_count("civil_in_criminal", criminal)
            .equals("civil_without_area.total", 0);
    };
    update!(case {
        practice_area: Some("direito-penal".to_string())
    })
    .await?;
    expect(&w.admin, 1).await;
    case.seal(w.admin.id).await?;
    expect(reader, 0).await;
    Ok(())
}

/// CPC arts. 139 VI, 191, 218 and 223 are rules of civil procedure: they do not move a criminal date.
#[laravel::test]
async fn a_criminal_date_set_by_hand_needs_a_criminal_ground(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = save(&app, &w.admin, facts(&w.criminal, "2027-02-01", CRIMINAL)).await?;
    let url = format!("/erp/juridico/prazos/{}/data", deadline.id);
    let send = async |basis: &str| {
        let now = Deadline::find_or_fail(deadline.id).await.expect("deadline");
        let form = [
            ("fatal_deadline", "2027-02-25".to_string()),
            ("soft_offset_days", "2".to_string()),
            ("basis", basis.to_string()),
            ("reason", "Decisão do juízo.".to_string()),
            ("seen_revision", now.revision()),
        ];
        app.put(&url).acting_as(&w.admin).form(form).await
    };
    for basis in ["judge_extension", "just_cause", "judge_fixed", "agreed_calendar"] {
        send(basis).await.assert_invalid(&["basis"]);
    }
    send("suspension").await.assert_redirect();
    let now = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(now.fatal_deadline, date(2027, 2, 25));
    let trail = now.calculation.expect("trail").to_string();
    assert!(trail.contains("Art. 798, § 4º, CPP"), "{trail}");
    Ok(())
}
