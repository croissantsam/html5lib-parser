//! Foreign content: SVG and MathML elements inside an HTML document.
//!
//! The tokenizer lowercases every tag name. These tables give back the names
//! and attributes that SVG and MathML keep in their own case.

use std::borrow::Cow;

use crate::sink::Namespace;

/// Returns the SVG name for a lowercase start tag name.
pub(super) fn svg_name(name: &str) -> &str {
    match name {
        "altglyph" => "altGlyph",
        "altglyphdef" => "altGlyphDef",
        "altglyphitem" => "altGlyphItem",
        "animatecolor" => "animateColor",
        "animatemotion" => "animateMotion",
        "animatetransform" => "animateTransform",
        "clippath" => "clipPath",
        "feblend" => "feBlend",
        "fecolormatrix" => "feColorMatrix",
        "fecomponenttransfer" => "feComponentTransfer",
        "fecomposite" => "feComposite",
        "feconvolvematrix" => "feConvolveMatrix",
        "fediffuselighting" => "feDiffuseLighting",
        "fedisplacementmap" => "feDisplacementMap",
        "fedistantlight" => "feDistantLight",
        "fedropshadow" => "feDropShadow",
        "feflood" => "feFlood",
        "fefunca" => "feFuncA",
        "fefuncb" => "feFuncB",
        "fefuncg" => "feFuncG",
        "fefuncr" => "feFuncR",
        "fegaussianblur" => "feGaussianBlur",
        "feimage" => "feImage",
        "femerge" => "feMerge",
        "femergenode" => "feMergeNode",
        "femorphology" => "feMorphology",
        "feoffset" => "feOffset",
        "fepointlight" => "fePointLight",
        "fespecularlighting" => "feSpecularLighting",
        "fespotlight" => "feSpotLight",
        "fetile" => "feTile",
        "feturbulence" => "feTurbulence",
        "foreignobject" => "foreignObject",
        "glyphref" => "glyphRef",
        "lineargradient" => "linearGradient",
        "radialgradient" => "radialGradient",
        "textpath" => "textPath",
        other => other,
    }
}

/// Returns `true` for a start tag that leaves foreign content.
///
/// These names belong to HTML, so the parser closes the foreign elements and
/// handles the tag in the body mode instead.
pub(super) fn is_breakout(name: &str, attributes: &[(Cow<'_, str>, Cow<'_, str>)]) -> bool {
    if matches!(
        name,
        "b" | "big"
            | "blockquote"
            | "body"
            | "br"
            | "center"
            | "code"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "em"
            | "embed"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "hr"
            | "i"
            | "img"
            | "li"
            | "listing"
            | "menu"
            | "meta"
            | "nobr"
            | "ol"
            | "p"
            | "pre"
            | "ruby"
            | "s"
            | "small"
            | "span"
            | "strong"
            | "strike"
            | "sub"
            | "sup"
            | "table"
            | "tt"
            | "u"
            | "ul"
            | "var"
    ) {
        return true;
    }
    name == "font"
        && attributes
            .iter()
            .any(|(key, _)| key == "color" || key == "face" || key == "size")
}

/// Returns `true` when children of the element are HTML content again.
///
/// A MathML `annotation-xml` is an integration point only when its `encoding`
/// attribute asks for HTML, so its children stay foreign otherwise.
pub(super) fn is_integration_point(
    namespace: Namespace,
    name: &str,
    encoding: Option<&str>,
) -> bool {
    match namespace {
        Namespace::Html => false,
        Namespace::Svg => matches!(name, "foreignObject" | "desc" | "title"),
        Namespace::MathMl => match name {
            "mi" | "mo" | "mn" | "ms" | "mtext" => true,
            "annotation-xml" => encoding.is_some_and(|value| {
                value.eq_ignore_ascii_case("text/html")
                    || value.eq_ignore_ascii_case("application/xhtml+xml")
            }),
            _ => false,
        },
    }
}

/// Returns `true` when a start tag named `tag` must use the SVG namespace.
///
/// Inside MathML every element stays MathML, except that `svg` in an
/// `annotation-xml` element switches to the SVG namespace.
pub(super) fn is_svg_switch(namespace: Namespace, name: &str, tag: &str) -> bool {
    tag == "svg" && namespace == Namespace::MathMl && name == "annotation-xml"
}

/// Returns `true` when the element is a MathML text integration point.
///
/// Its children are HTML, except for `mglyph` and `malignmark`, which stay in
/// the MathML namespace.
pub(super) fn is_mathml_text_integration_point(namespace: Namespace, name: &str) -> bool {
    namespace == Namespace::MathMl && matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext")
}

/// Returns `true` when a foreign element is in the specification's special
/// category.
///
/// Such an element keeps an end tag from closing an HTML element below it, so
/// the walk of the body rules stops there.
pub(super) fn is_special(namespace: Namespace, name: &str) -> bool {
    match namespace {
        Namespace::Html => false,
        Namespace::Svg => matches!(name, "foreignObject" | "desc" | "title"),
        Namespace::MathMl => matches!(name, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"),
    }
}

/// Returns the namespace prefix and local name of a foreign attribute.
///
/// The parser adjusts only the names in the specification's list. Every other
/// name keeps its colon, so `xml:base` stays one name. The pinned corpus keeps
/// that older list, which has `xlink` and `xml` but not `xml:base`.
pub(super) fn foreign_attribute(name: &str) -> Option<(&'static str, &str)> {
    let (prefix, local) = name.split_once(':')?;
    match prefix {
        "xlink"
            if matches!(
                local,
                "actuate" | "arcrole" | "href" | "role" | "show" | "title" | "type"
            ) =>
        {
            Some(("xlink", local))
        }
        "xml" if matches!(local, "lang" | "space") => Some(("xml", local)),
        "xmlns" if local == "xlink" => Some(("xmlns", local)),
        _ => None,
    }
}

/// Returns the attribute name with the case adjustments of `namespace`.
pub(super) fn adjusted_attribute(namespace: Namespace, name: &str) -> &str {
    match namespace {
        Namespace::Html => name,
        Namespace::MathMl => match name {
            "definitionurl" => "definitionURL",
            other => other,
        },
        Namespace::Svg => match name {
            "attributename" => "attributeName",
            "attributetype" => "attributeType",
            "basefrequency" => "baseFrequency",
            "baseprofile" => "baseProfile",
            "calcmode" => "calcMode",
            "clippathunits" => "clipPathUnits",
            "diffuseconstant" => "diffuseConstant",
            "edgemode" => "edgeMode",
            "filterunits" => "filterUnits",
            "glyphref" => "glyphRef",
            "gradienttransform" => "gradientTransform",
            "gradientunits" => "gradientUnits",
            "kernelmatrix" => "kernelMatrix",
            "kernelunitlength" => "kernelUnitLength",
            "keypoints" => "keyPoints",
            "keysplines" => "keySplines",
            "keytimes" => "keyTimes",
            "lengthadjust" => "lengthAdjust",
            "limitingconeangle" => "limitingConeAngle",
            "markerheight" => "markerHeight",
            "markerunits" => "markerUnits",
            "markerwidth" => "markerWidth",
            "maskcontentunits" => "maskContentUnits",
            "maskunits" => "maskUnits",
            "numoctaves" => "numOctaves",
            "pathlength" => "pathLength",
            "patterncontentunits" => "patternContentUnits",
            "patterntransform" => "patternTransform",
            "patternunits" => "patternUnits",
            "pointsatx" => "pointsAtX",
            "pointsaty" => "pointsAtY",
            "pointsatz" => "pointsAtZ",
            "preservealpha" => "preserveAlpha",
            "preserveaspectratio" => "preserveAspectRatio",
            "primitiveunits" => "primitiveUnits",
            "refx" => "refX",
            "refy" => "refY",
            "repeatcount" => "repeatCount",
            "repeatdur" => "repeatDur",
            "requiredextensions" => "requiredExtensions",
            "requiredfeatures" => "requiredFeatures",
            "specularconstant" => "specularConstant",
            "specularexponent" => "specularExponent",
            "spreadmethod" => "spreadMethod",
            "startoffset" => "startOffset",
            "stddeviation" => "stdDeviation",
            "stitchtiles" => "stitchTiles",
            "surfacescale" => "surfaceScale",
            "systemlanguage" => "systemLanguage",
            "tablevalues" => "tableValues",
            "targetx" => "targetX",
            "targety" => "targetY",
            "textlength" => "textLength",
            "viewbox" => "viewBox",
            "viewtarget" => "viewTarget",
            "xchannelselector" => "xChannelSelector",
            "ychannelselector" => "yChannelSelector",
            "zoomandpan" => "zoomAndPan",
            other => other,
        },
    }
}
