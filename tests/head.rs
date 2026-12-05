mod common;

use laravel::head;
use laravel::testing::prelude::*;
use laravel::view::view;

#[laravel::test(app = common::create)]
async fn the_tags_link_to_the_image_and_describe_it(app: Application) {
    let parameters = og_image::params([
        ("title", "Hello & welcome"),
        ("description", "A page"),
        ("subtitle", "Sub"),
    ]);
    let url = og_image::url(parameters.clone()).unwrap().replace('&', "&amp;");
    let tags = og_image::tags(&parameters).unwrap();

    for tag in [
        r#"<meta property="og:title" content="Hello &amp; welcome">"#.to_owned(),
        r#"<meta property="og:description" content="A page">"#.to_owned(),
        format!(r#"<meta property="og:image" content="{url}">"#),
        r#"<meta property="og:image:type" content="image/jpeg">"#.to_owned(),
        r#"<meta property="og:image:width" content="1200">"#.to_owned(),
        r#"<meta property="og:image:height" content="630">"#.to_owned(),
        r#"<meta name="twitter:card" content="summary_large_image">"#.to_owned(),
        format!(r#"<meta name="twitter:image" content="{url}">"#),
    ] {
        assert!(tags.contains(&tag), "{tag} in:\n{tags}");
    }

    assert!(!tags.contains("og:type"), "only the parameters that are given");
    drop(app);
}

#[laravel::test(app = common::create)]
async fn templates_can_add_the_tags_and_the_url(app: Application) {
    let html = view("test::page", ()).render().unwrap().into_string();

    let tags_url = og_image::url([
        ("title", "Hello & welcome"),
        ("description", "A page"),
        ("button", "Read more"),
    ])
    .unwrap()
    .replace('&', "&amp;");
    let url = og_image::url([("title", "Hello")]).unwrap().replace('&', "&amp;");

    assert!(
        html.contains(&format!(r#"<meta property="og:image" content="{tags_url}">"#)),
        "{html}"
    );
    assert!(
        html.contains(r#"<meta property="og:title" content="Hello &amp; welcome">"#),
        "{html}"
    );
    assert!(html.contains(&format!("<p>{url}</p>")), "{html}");
    drop(app);
}

fn with_head_route() -> Application {
    common::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/post", async || -> laravel::Result<laravel::view::View> {
                    head::merge(og_image::head([("title", "My post"), ("type", "article")])?);

                    Ok(view("test::layout", ()))
                });
            });
        })
        .create()
}

#[laravel::test(app = with_head_route)]
async fn handlers_can_merge_the_image_into_the_head(app: Application) {
    let url = og_image::url([("title", "My post"), ("type", "article")])
        .unwrap()
        .replace('&', "&amp;");

    app.get("/post")
        .await
        .assert_ok()
        .assert_see_html(&format!(r#"<meta property="og:image" content="{url}">"#))
        .assert_see_html(r#"<meta property="og:image:type" content="image/jpeg">"#)
        .assert_see_html(r#"<meta property="og:image:width" content="1200">"#)
        .assert_see_html(r#"<meta property="og:title" content="My post">"#)
        .assert_see_html(r#"<meta property="og:type" content="article">"#)
        .assert_see_html(r#"<meta name="twitter:card" content="summary_large_image">"#)
        .assert_see_html(&format!(r#"<meta name="twitter:image" content="{url}">"#));
}
