//! The words of web pages and style sheets, and where in them they belong. The most common ones are first.
use crate::languages::Language;

/// The words of a language that go at a place.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub lists: Vec<&'static str>,
    /// Whether only these belong there, so that they are better than others from the text.
    pub is_exact: bool,
    /// Whether it is where people write to people, in a page.
    pub is_prose: bool,
}

impl Words {
    fn exact(lists: &[&'static str]) -> Words {
        Words { lists: lists.to_vec(), is_exact: true, is_prose: false }
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static str> {
        self.lists.iter().flat_map(|list| list.split_whitespace())
    }
}

/// The words that go after `before`, which is the text up to the start of the word that is written.
pub fn words_at(language: &Language, before: &str) -> Words {
    match language.lexer {
        "css" => style_words(before),
        "hypertext" => page_words(language, before),
        _ => Words { lists: language.words.iter().map(|(_, words)| *words).collect(), ..Words::default() },
    }
}

/// The start of what comes after the last `open`, if that isn't closed. It counts in small and capital letters.
fn inside(before: &str, open: &str, close: &str) -> Option<usize> {
    let bytes = before.as_bytes();
    let last = |what: &str| {
        let is_there = |at: &usize| bytes[*at..].len() >= what.len()
            && bytes[*at..*at + what.len()].eq_ignore_ascii_case(what.as_bytes());
        places_back(bytes, what.as_bytes()[0]).find(is_there)
    };
    let start = last(open)? + open.len();
    last(close).is_none_or(|end| end < start).then_some(start)
}

/// The places of a byte, the last one first.
fn places_back(bytes: &[u8], byte: u8) -> impl Iterator<Item = usize> {
    bytes.iter().enumerate().rev().filter(move |(_, other)| **other == byte).map(|(at, _)| at)
}

fn page_words(language: &Language, before: &str) -> Words {
    let own = |set: usize| {
        let lists = language.words.iter().filter(|(other, _)| *other == set).map(|(_, words)| *words);
        Words { lists: lists.collect(), ..Words::default() }
    };
    // The numbers are those of the lexer.
    if inside(before, "<?", "?>").is_some() {
        return own(4);
    }
    for (open, close) in [("<script", "</script"), ("<style", "</style")] {
        let Some(start) = inside(before, open, close) else { continue };
        // Before that, the tag itself isn't finished.
        let Some(end) = tag_end(&before[start..]) else { break };
        let is_style = open == "<style";
        return if is_style { style_words(&before[start + end..]) } else { own(1) };
    }
    match open_tag(before) {
        None => Words { is_prose: true, ..Words::default() },
        Some("" | "/") => Words::exact(&[TAGS]),
        // The value of an attribute, or something like `v-on:click`.
        Some(tag) if tag.ends_with(['=', ':', '@', '.', '{']) || is_in_quotes(tag) => Words::default(),
        Some(_) => Words::exact(&[ATTRIBUTES]),
    }
}

/// Where a tag ends in a text that starts within it. What is in quotes doesn't count.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match quote {
            Some(other) if c == other => quote = None,
            Some(_) => {}
            None if c == '>' => return Some(at + 1),
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    None
}

fn is_in_quotes(tag: &str) -> bool {
    let mut quote = None;
    for c in tag.chars().filter(|c| matches!(c, '"' | '\'')) {
        match quote {
            Some(other) if c == other => quote = None,
            Some(_) => {}
            None => quote = Some(c),
        }
    }
    quote.is_some()
}

/// What is there of a tag at the end of the text, without its `<`.
fn open_tag(before: &str) -> Option<&str> {
    let starts = |at: &usize| {
        let next = before[at + 1..].chars().next();
        next.is_none_or(|c| c == '/' || c.is_ascii_alphabetic())
    };
    let start = places_back(before.as_bytes(), b'<').find(starts)? + 1;
    tag_end(&before[start..]).is_none().then_some(&before[start..])
}

/// The words that go at a place of a style sheet.
fn style_words(before: &str) -> Words {
    match before.chars().next_back() {
        Some('@') => return Words::exact(&[AT_RULES]),
        // The name of a class, of a variable or of a colour in digits is up to people.
        Some('.' | '#' | '$' | '-') => return Words::default(),
        _ => {}
    }
    let start = before.rfind(['{', '}', ';']).map_or(0, |at| at + 1);
    let line = before[start..].trim_start();
    if let Some((name, _)) = line.split_once(':') {
        let is_variable = name.starts_with(['$', '@']) || name.starts_with("--");
        if name.trim_end().ends_with("color") || matches!(name.trim_end(), "fill" | "stroke") {
            return Words::exact(&[COLOURS, VALUES]);
        }
        if is_variable || PROPERTIES.split_whitespace().any(|property| property == name.trim_end()) {
            return Words::exact(&[VALUES, COLOURS]);
        }
        return if before.ends_with(':') { Words::exact(&[PSEUDO]) } else { Words::exact(&[TAGS]) };
    }
    if line.starts_with('@') {
        return Words::exact(&[MEDIA]);
    }
    match block(before) {
        // At the top, and in blocks such as `@media`, there are more rules.
        None => Words::exact(&[TAGS]),
        Some(head) if RULES_WITHIN.iter().any(|rule| head.starts_with(rule)) => Words::exact(&[TAGS]),
        Some(_) => Words::exact(&[PROPERTIES]),
    }
}

/// What is written before the bracket of the block at the end of the text.
fn block(before: &str) -> Option<&str> {
    let mut depth = 0;
    let open = before.bytes().enumerate().rev().find(|(_, c)| {
        match c {
            b'}' => depth += 1,
            b'{' if depth == 0 => return true,
            b'{' => depth -= 1,
            _ => {}
        }
        false
    });
    let head = &before[..open?.0];
    Some(head[head.rfind(['{', '}', ';']).map_or(0, |at| at + 1)..].trim_start())
}

const RULES_WITHIN: [&str; 7] =
    ["@media", "@supports", "@layer", "@container", "@scope", "@starting-style", "@document"];

pub const TAGS: &str = "div span p a img button input section header footer main nav article aside ul ol li table \
    h1 h2 h3 h4 h5 h6 form label select option textarea script style link meta title head body html strong em small \
    br hr video audio source picture figure figcaption canvas svg iframe template slot dialog details summary code \
    pre blockquote thead tbody tfoot tr th td caption col colgroup fieldset legend optgroup datalist output \
    progress meter abbr address area b base bdi bdo cite data dd del dfn dl dt embed hgroup i ins kbd map mark menu \
    noscript object param q rp rt ruby s samp search sub sup time track u var wbr";

pub const ATTRIBUTES: &str = "class id href src style type name value alt title content rel target placeholder for \
    action method disabled required checked selected readonly hidden width height lang charset role tabindex \
    aria-label aria-hidden aria-labelledby aria-describedby aria-expanded aria-controls aria-current aria-live \
    aria-pressed aria-selected aria-checked aria-disabled aria-haspopup aria-modal aria-invalid aria-required \
    aria-valuemax aria-valuemin aria-valuenow aria-valuetext aria-orientation aria-owns aria-atomic aria-busy \
    aria-activedescendant aria-autocomplete aria-colcount aria-colindex aria-colspan aria-details aria-errormessage \
    aria-flowto aria-keyshortcuts aria-level aria-multiline aria-multiselectable aria-placeholder aria-posinset \
    aria-readonly aria-relevant aria-roledescription aria-rowcount aria-rowindex aria-rowspan aria-setsize \
    aria-sort onclick onchange oninput onsubmit onload onkeydown onkeyup onkeypress onfocus onblur onmouseover \
    onmouseout onmousedown onmouseup onmousemove onmouseenter onmouseleave ondblclick onscroll onresize onerror \
    onselect onreset ondrag ondragend ondragenter ondragleave ondragover ondragstart ondrop oncopy oncut onpaste \
    oncontextmenu onwheel ontoggle onplay onpause onended onplaying onwaiting oncanplay ontimeupdate onvolumechange \
    onloadedmetadata onloadeddata oninvalid onbeforeunload onpointerdown onpointerup onpointermove onpointerenter \
    onpointerleave onpointerover onpointerout onpointercancel accept accept-charset accesskey allow allowfullscreen \
    as async autocapitalize autocomplete autofocus autoplay cite cols colspan contenteditable controls coords \
    crossorigin data datetime decoding default defer dir dirname download draggable enctype enterkeyhint \
    fetchpriority form formaction formenctype formmethod formnovalidate formtarget headers high hreflang http-equiv \
    imagesizes imagesrcset inert inputmode integrity is ismap itemid itemprop itemref itemscope itemtype kind label \
    list loading loop low max maxlength media min minlength multiple muted nomodule nonce novalidate open optimum \
    part pattern ping playsinline popover popovertarget popovertargetaction poster preload property referrerpolicy \
    reversed rows rowspan sandbox scope shape size sizes slot span spellcheck srcdoc srclang srcset start step \
    translate usemap wrap xmlns";

pub const AT_RULES: &str = "media import keyframes font-face supports layer container charset namespace page \
    property scope starting-style counter-style font-feature-values font-palette-values view-transition \
    position-try use forward mixin include extend function return if else for each while at-root debug warn error \
    plugin";

pub const PSEUDO: &str = "hover focus active before after first-child last-child nth-child not root focus-visible \
    focus-within disabled enabled checked visited placeholder selection marker is where has empty target link lang \
    dir first-of-type last-of-type nth-last-child nth-last-of-type nth-of-type only-child only-of-type first-letter \
    first-line any-link autofill backdrop cue default defined file-selector-button first fullscreen host \
    host-context in-range indeterminate invalid left modal open optional out-of-range part paused \
    picture-in-picture placeholder-shown playing popover-open read-only read-write required right scope slotted \
    state target-within user-invalid user-valid valid view-transition view-transition-group \
    view-transition-image-pair view-transition-new view-transition-old";

pub const MEDIA: &str = "screen and not only or min-width max-width width min-height max-height height \
    prefers-color-scheme prefers-reduced-motion orientation portrait landscape dark light print all hover pointer \
    any-hover any-pointer fine coarse none reduce no-preference aspect-ratio min-aspect-ratio max-aspect-ratio \
    resolution min-resolution max-resolution prefers-contrast prefers-reduced-transparency forced-colors \
    color-gamut display-mode standalone dynamic-range inverted-colors scripting update overflow-block \
    overflow-inline from to important url layer supports inline-size block-size";

pub const PROPERTIES: &str = "color display margin padding width height background border position font-size \
    font-weight font-family background-color border-radius top right bottom left flex flex-direction \
    justify-content align-items gap grid grid-template-columns grid-template-rows text-align text-decoration \
    text-transform line-height letter-spacing opacity overflow overflow-x overflow-y z-index cursor box-shadow \
    box-sizing transition transform animation content max-width min-width max-height min-height margin-top \
    margin-right margin-bottom margin-left padding-top padding-right padding-bottom padding-left white-space \
    visibility object-fit filter outline list-style float clear font fill stroke accent-color align-content \
    align-self all anchor-name animation-composition animation-delay animation-direction animation-duration \
    animation-fill-mode animation-iteration-count animation-name animation-play-state animation-range \
    animation-range-end animation-range-start animation-timeline animation-timing-function appearance aspect-ratio \
    backdrop-filter backface-visibility background-attachment background-blend-mode background-clip \
    background-image background-origin background-position background-position-x background-position-y \
    background-repeat background-size block-size border-block border-block-color border-block-end \
    border-block-end-color border-block-end-style border-block-end-width border-block-start \
    border-block-start-color border-block-start-style border-block-start-width border-block-style \
    border-block-width border-bottom border-bottom-color border-bottom-left-radius border-bottom-right-radius \
    border-bottom-style border-bottom-width border-collapse border-color border-end-end-radius \
    border-end-start-radius border-image border-image-outset border-image-repeat border-image-slice \
    border-image-source border-image-width border-inline border-inline-color border-inline-end \
    border-inline-end-color border-inline-end-style border-inline-end-width border-inline-start \
    border-inline-start-color border-inline-start-style border-inline-start-width border-inline-style \
    border-inline-width border-left border-left-color border-left-style border-left-width border-right \
    border-right-color border-right-style border-right-width border-spacing border-start-end-radius \
    border-start-start-radius border-style border-top border-top-color border-top-left-radius \
    border-top-right-radius border-top-style border-top-width border-width box-decoration-break break-after \
    break-before break-inside caption-side caret-color clip clip-path clip-rule color-interpolation-filters \
    color-scheme column-count column-fill column-gap column-rule column-rule-color column-rule-style \
    column-rule-width column-span column-width columns contain contain-intrinsic-block-size \
    contain-intrinsic-height contain-intrinsic-inline-size contain-intrinsic-size contain-intrinsic-width container \
    container-name container-type content-visibility counter-increment counter-reset counter-set direction \
    empty-cells field-sizing fill-opacity fill-rule flex-basis flex-flow flex-grow flex-shrink flex-wrap \
    font-display font-feature-settings font-kerning font-language-override font-optical-sizing font-palette \
    font-size-adjust font-stretch font-style font-synthesis font-synthesis-small-caps font-synthesis-style \
    font-synthesis-weight font-variant font-variant-alternates font-variant-caps font-variant-east-asian \
    font-variant-emoji font-variant-ligatures font-variant-numeric font-variant-position font-variation-settings \
    forced-color-adjust grid-area grid-auto-columns grid-auto-flow grid-auto-rows grid-column grid-column-end \
    grid-column-start grid-row grid-row-end grid-row-start grid-template grid-template-areas hanging-punctuation \
    hyphenate-character hyphenate-limit-chars hyphens image-orientation image-rendering initial-letter inline-size \
    inset inset-block inset-block-end inset-block-start inset-inline inset-inline-end inset-inline-start isolation \
    justify-items justify-self line-break line-clamp list-style-image list-style-position list-style-type \
    margin-block margin-block-end margin-block-start margin-inline margin-inline-end margin-inline-start marker \
    marker-end marker-mid marker-start mask mask-border mask-clip mask-composite mask-image mask-mode mask-origin \
    mask-position mask-repeat mask-size mask-type max-block-size max-inline-size min-block-size min-inline-size \
    mix-blend-mode object-position offset offset-anchor offset-distance offset-path offset-position offset-rotate \
    order orphans outline-color outline-offset outline-style outline-width overflow-anchor overflow-block \
    overflow-clip-margin overflow-inline overflow-wrap overscroll-behavior overscroll-behavior-block \
    overscroll-behavior-inline overscroll-behavior-x overscroll-behavior-y padding-block padding-block-end \
    padding-block-start padding-inline padding-inline-end padding-inline-start page paint-order perspective \
    perspective-origin place-content place-items place-self pointer-events position-anchor position-area \
    position-try print-color-adjust quotes resize rotate row-gap ruby-align ruby-position scale scroll-behavior \
    scroll-margin scroll-margin-block scroll-margin-block-end scroll-margin-block-start scroll-margin-bottom \
    scroll-margin-inline scroll-margin-inline-end scroll-margin-inline-start scroll-margin-left scroll-margin-right \
    scroll-margin-top scroll-padding scroll-padding-block scroll-padding-block-end scroll-padding-block-start \
    scroll-padding-bottom scroll-padding-inline scroll-padding-inline-end scroll-padding-inline-start \
    scroll-padding-left scroll-padding-right scroll-padding-top scroll-snap-align scroll-snap-stop scroll-snap-type \
    scroll-timeline scroll-timeline-axis scroll-timeline-name scrollbar-color scrollbar-gutter scrollbar-width \
    shape-image-threshold shape-margin shape-outside src stroke-dasharray stroke-dashoffset stroke-linecap \
    stroke-linejoin stroke-miterlimit stroke-opacity stroke-width tab-size table-layout text-align-last text-anchor \
    text-combine-upright text-decoration-color text-decoration-line text-decoration-skip-ink text-decoration-style \
    text-decoration-thickness text-emphasis text-emphasis-color text-emphasis-position text-emphasis-style \
    text-indent text-justify text-orientation text-overflow text-rendering text-shadow text-underline-offset \
    text-underline-position text-wrap text-wrap-mode text-wrap-style touch-action transform-box transform-origin \
    transform-style transition-behavior transition-delay transition-duration transition-property \
    transition-timing-function translate unicode-bidi unicode-range user-select vertical-align view-timeline \
    view-timeline-axis view-timeline-inset view-timeline-name view-transition-name white-space-collapse widows \
    will-change word-break word-spacing word-wrap writing-mode zoom ascent-override descent-override \
    dominant-baseline flood-color flood-opacity interpolate-size line-gap-override margin-trim page-break-after \
    page-break-before page-break-inside scroll-marker-group shape-rendering size size-adjust stop-color \
    stop-opacity text-box text-size-adjust timeline-scope vector-effect view-transition-class";

pub const VALUES: &str = "none auto flex grid block inline inline-block inline-flex inline-grid center absolute \
    relative fixed sticky static solid transparent inherit initial unset revert var calc rgb rgba hsl hsla url bold \
    normal italic pointer hidden visible scroll cover contain space-between space-around space-evenly flex-start \
    flex-end start end left right top bottom column row wrap nowrap stretch baseline uppercase lowercase capitalize \
    underline ease ease-in ease-out ease-in-out linear linear-gradient radial-gradient conic-gradient \
    repeating-linear-gradient repeating-radial-gradient translate translateX translateY translateZ translate3d \
    scale scaleX scaleY rotate rotateX rotateY rotateZ skew skewX skewY matrix matrix3d perspective repeat \
    no-repeat repeat-x repeat-y minmax auto-fit auto-fill fit-content max-content min-content min max clamp \
    border-box content-box padding-box sans-serif serif monospace system-ui cursive fantasy ui-monospace ui-rounded \
    ui-sans-serif ui-serif blur brightness contrast drop-shadow grayscale hue-rotate invert opacity saturate sepia \
    cubic-bezier steps step-start step-end infinite alternate alternate-reverse reverse forwards backwards both \
    running paused all important currentColor attr env counter counters color-mix light-dark oklch oklab lab lch \
    hwb color format local dashed dotted double groove ridge inset outset ellipsis clip break-word break-all \
    keep-all anywhere pre pre-wrap pre-line break-spaces balance pretty bolder lighter oblique small-caps small \
    medium large x-small xx-small x-large xx-large smaller larger thin thick default move text wait help crosshair \
    grab grabbing not-allowed progress zoom-in zoom-out col-resize row-resize ew-resize ns-resize e-resize n-resize \
    s-resize w-resize copy alias cell context-menu no-drop all-scroll fill scale-down collapse separate table \
    table-cell table-row inline-table flow-root contents list-item disc circle square decimal lower-alpha \
    lower-roman upper-alpha upper-roman inside outside justify middle sub super text-top text-bottom row-reverse \
    column-reverse wrap-reverse dense span subgrid ellipse polygon path rect closest-side farthest-corner \
    farthest-side closest-corner to from at multiply screen overlay darken lighten color-dodge color-burn \
    hard-light soft-light difference exclusion hue saturation luminosity isolate smooth mandatory proximity \
    vertical horizontal vertical-lr vertical-rl horizontal-tb ltr rtl swap fallback optional optimizeLegibility \
    optimizeSpeed geometricPrecision antialiased manual preserve-3d flat line-through overline wavy";

pub const COLOURS: &str = "white black red green blue yellow orange purple pink gray grey brown cyan magenta gold \
    silver navy teal lime aqua maroon olive fuchsia indigo violet aliceblue antiquewhite aquamarine azure beige \
    bisque blanchedalmond blueviolet burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson \
    darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange \
    darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet \
    deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen gainsboro ghostwhite \
    goldenrod greenyellow honeydew hotpink indianred ivory khaki lavender lavenderblush lawngreen lemonchiffon \
    lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon \
    lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow limegreen linen \
    mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen \
    mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite oldlace olivedrab \
    orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru plum powderblue \
    rebeccapurple rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna skyblue slateblue \
    slategray slategrey snow springgreen steelblue tan thistle tomato turquoise wheat whitesmoke yellowgreen";
