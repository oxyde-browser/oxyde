# Web Platform Tests

Produit par `cargo run --release -p rutilium-wpt -- --publier custom-elements shadow-dom`, sur la suite
`web-platform-tests/wpt` déposée dans `vendor/wpt`. Seuls les tests `testharness.js`
destinés à une fenêtre sont exécutés ; un fichier est « entièrement réussi » quand le
harnais va au bout et que tous ses sous-tests passent.

**Sous-tests réussis : 2857 / 5591 (51,1 %)** — fichiers entièrement réussis : 65 / 599 (10,9 %).

Le taux en sous-tests surestime la conformité : un fichier qui plante ou que le harnais
abandonne ne rapporte aucun sous-test, donc n'en fait échouer aucun. Le taux en fichiers
est le plus honnête des deux.

| Dossier | Fichiers réussis | Sous-tests réussis |
|---|---:|---:|
| `custom-elements` | 4 / 52 | 228 / 683 (33,4 %) |
| `custom-elements/form-associated` | 1 / 28 | 2 / 130 (1,5 %) |
| `custom-elements/htmlconstructor` | 0 / 2 | 1 / 20 (5,0 %) |
| `custom-elements/parser` | 4 / 18 | 21 / 56 (37,5 %) |
| `custom-elements/reactions` | 6 / 29 | 128 / 335 (38,2 %) |
| `custom-elements/reactions/customized-builtins` | 1 / 28 | 1 / 151 (0,7 %) |
| `custom-elements/registries` | 1 / 57 | 2165 / 3006 (72,0 %) |
| `custom-elements/state` | 0 / 6 | 2 / 18 (11,1 %) |
| `custom-elements/upgrading` | 1 / 7 | 11 / 29 (37,9 %) |
| `shadow-dom` | 19 / 76 | 198 / 503 (39,4 %) |
| `shadow-dom/declarative` | 3 / 20 | 8 / 53 (15,1 %) |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets` | 0 / 37 | 1 / 57 (1,8 %) |
| `shadow-dom/focus` | 3 / 38 | 28 / 109 (25,7 %) |
| `shadow-dom/focus-navigation` | 4 / 23 | 11 / 46 (23,9 %) |
| `shadow-dom/focus-navigation/menu/tentative` | 0 / 1 | 0 / 1 (0,0 %) |
| `shadow-dom/focus-navigation/reading-flow` | 7 / 98 | 14 / 138 (10,1 %) |
| `shadow-dom/focus-navigation/tentative` | 2 / 4 | 2 / 4 (50,0 %) |
| `shadow-dom/leaktests` | 1 / 4 | 11 / 16 (68,8 %) |
| `shadow-dom/reference-target/tentative` | 0 / 17 | 0 / 114 (0,0 %) |
| `shadow-dom/untriaged/elements-and-dom-objects/extensions-to-element-interface/attributes` | 0 / 1 | 0 / 1 (0,0 %) |
| `shadow-dom/untriaged/elements-and-dom-objects/extensions-to-element-interface/methods` | 0 / 2 | 0 / 2 (0,0 %) |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes` | 0 / 7 | 0 / 11 (0,0 %) |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods` | 0 / 5 | 0 / 8 (0,0 %) |
| `shadow-dom/untriaged/events` | 1 / 1 | 1 / 1 (100,0 %) |
| `shadow-dom/untriaged/events/event-dispatch` | 0 / 2 | 0 / 2 (0,0 %) |
| `shadow-dom/untriaged/events/event-retargeting` | 1 / 2 | 2 / 3 (66,7 %) |
| `shadow-dom/untriaged/events/retargeting-focus-events` | 0 / 3 | 0 / 8 (0,0 %) |
| `shadow-dom/untriaged/events/retargeting-relatedtarget` | 0 / 3 | 0 / 3 (0,0 %) |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/html-forms` | 0 / 3 | 0 / 6 (0,0 %) |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/inert-html-elements` | 0 / 2 | 0 / 2 (0,0 %) |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation` | 6 / 14 | 22 / 59 (37,3 %) |
| `shadow-dom/untriaged/styles` | 0 / 4 | 0 / 7 (0,0 %) |
| `shadow-dom/untriaged/user-interaction/active-element` | 0 / 2 | 0 / 2 (0,0 %) |
| `shadow-dom/untriaged/user-interaction/editing` | 0 / 1 | 0 / 3 (0,0 %) |
| `shadow-dom/untriaged/user-interaction/ranges-and-selections` | 0 / 2 | 0 / 4 (0,0 %) |

## Fichiers non entièrement réussis

| Fichier | Sous-tests | Cause |
|---|---:|---|
| `custom-elements/CustomElementRegistry-constructor-and-callbacks-are-held-strongly.html` | 1 / 5 |  |
| `custom-elements/CustomElementRegistry-getName.html` | 1 / 4 |  |
| `custom-elements/CustomElementRegistry.html` | 31 / 46 | harnais : Uncaught Error: assert_true: expected true got false |
| `custom-elements/Document-createElement-customized-builtins.html` | 0 / 4 |  |
| `custom-elements/Document-createElement-svg.svg` | 1 / 2 |  |
| `custom-elements/Document-createElement.html` | 11 / 36 | harnais : délai du harnais dépassé |
| `custom-elements/Document-createElementNS-customized-builtins.html` | 0 / 3 |  |
| `custom-elements/Document-createElementNS-prefix-timing.html` | 0 / 3 |  |
| `custom-elements/Document-createElementNS.html` | 2 / 4 |  |
| `custom-elements/ElementInternals-accessibility-values.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/ElementInternals-accessibility.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/ElementInternals-accessibility.tentative.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/ElementInternals-role.html` | 0 / 68 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/HTMLElement-attachInternals.html` | 0 / 4 |  |
| `custom-elements/HTMLElement-constructor-customized-builtins.html` | 0 / 2 |  |
| `custom-elements/HTMLElement-constructor.html` | 7 / 12 |  |
| `custom-elements/adopted-callback.html` | 33 / 71 | harnais : délai du harnais dépassé |
| `custom-elements/attribute-changed-callback.html` | 10 / 13 |  |
| `custom-elements/builtin-coverage.html` | 0 / 110 |  |
| `custom-elements/connected-callback-before-insertion-steps.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/connected-callbacks-html-fragment-parsing.html` | 0 / 8 |  |
| `custom-elements/connected-callbacks.html` | 33 / 40 | harnais : délai du harnais dépassé |
| `custom-elements/createElement-reentrant-construction.window.js` | 1 / 2 |  |
| `custom-elements/cross-realm-callback-report-exception.html` | 0 / 5 |  |
| `custom-elements/custom-element-reaction-queue.html` | 2 / 6 |  |
| `custom-elements/customized-built-in-constructor-exceptions.html` | 0 / 5 |  |
| `custom-elements/disconnected-callbacks.html` | 33 / 40 | harnais : délai du harnais dépassé |
| `custom-elements/element-internals-aria-element-reflection-shadow-including-root.tentative.html` | 0 / 7 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/element-internals-aria-element-reflection.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/element-internals-behaviors.tentative.html` | 6 / 18 |  |
| `custom-elements/element-internals-shadowroot.html` | 0 / 7 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/enqueue-custom-element-callback-reactions-inside-another-callback.html` | 7 / 8 |  |
| `custom-elements/form-associated/ElementInternals-NotSupportedError.html` | 0 / 1 |  |
| `custom-elements/form-associated/ElementInternals-behavior-accessibility.tentative.html` | 0 / 0 | harnais : Uncaught ReferenceError: HTMLSubmitButtonBehavior n'est pas défini |
| `custom-elements/form-associated/ElementInternals-form.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/ElementInternals-labels.html` | 0 / 3 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/ElementInternals-setFormValue-nullish-value.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/ElementInternals-setFormValue.html` | 0 / 55 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/ElementInternals-setValidity-normalize-newlines.html` | 0 / 2 |  |
| `custom-elements/form-associated/ElementInternals-submit-behavior-default-invalidation.tentative.html` | 0 / 3 |  |
| `custom-elements/form-associated/ElementInternals-submit-behavior-dialog.tentative.html` | 0 / 0 | harnais : Uncaught ReferenceError: HTMLSubmitButtonBehavior n'est pas défini |
| `custom-elements/form-associated/ElementInternals-submit-behavior.tentative.html` | 0 / 0 | harnais : Uncaught ReferenceError: HTMLSubmitButtonBehavior n'est pas défini |
| `custom-elements/form-associated/ElementInternals-target-element-is-held-strongly.html` | 0 / 1 |  |
| `custom-elements/form-associated/ElementInternals-validation.html` | 0 / 14 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/disabled-delegatesFocus.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/fieldset-elements-after-upgrade.html` | 0 / 1 |  |
| `custom-elements/form-associated/fieldset-elements-during-construction.html` | 0 / 1 |  |
| `custom-elements/form-associated/fieldset-elements.html` | 0 / 1 |  |
| `custom-elements/form-associated/form-associated-callback-form-attribute-removal.html` | 0 / 3 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/form-associated-callback-order-move.html` | 0 / 3 |  |
| `custom-elements/form-associated/form-associated-callback-order.html` | 0 / 6 |  |
| `custom-elements/form-associated/form-associated-callback.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/form-disabled-callback.html` | 1 / 10 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/form-disabled-legend.html` | 0 / 6 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/form-associated/form-elements-namedItem.html` | 0 / 3 |  |
| `custom-elements/form-associated/form-reset-callback.html` | 0 / 3 |  |
| `custom-elements/form-associated/form-upgrade-reactions.html` | 0 / 6 |  |
| `custom-elements/form-associated/label-delegatesFocus.html` | 0 / 2 |  |
| `custom-elements/form-associated/upgrade-pseudo-class-invalidation.html` | 0 / 5 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/htmlconstructor/newtarget-customized-builtins.html` | 0 / 10 |  |
| `custom-elements/htmlconstructor/newtarget.html` | 1 / 10 |  |
| `custom-elements/microtasks-and-constructors.html` | 4 / 5 |  |
| `custom-elements/parser/parser-constructs-custom-element-synchronously.html` | 0 / 1 |  |
| `custom-elements/parser/parser-constructs-custom-elements-with-prefix.xhtml` | 0 / 1 |  |
| `custom-elements/parser/parser-custom-element-in-foreign-content.html` | 0 / 0 | harnais : Uncaught Bad |
| `custom-elements/parser/parser-fallsback-to-unknown-element.html` | 0 / 4 |  |
| `custom-elements/parser/parser-sets-attributes-after-autonomous-constructor.html` | 1 / 3 |  |
| `custom-elements/parser/parser-sets-attributes-after-built-in-constructor.html` | 0 / 9 |  |
| `custom-elements/parser/parser-sets-attributes-after-built-in-html-script-constructor.html` | 0 / 7 |  |
| `custom-elements/parser/parser-sets-attributes-and-children.html` | 2 / 5 |  |
| `custom-elements/parser/parser-uses-constructed-element.html` | 0 / 0 | harnais : Uncaught TypeError: le constructeur de <instantiates-itself-before-super> a rendu un autre objet |
| `custom-elements/parser/parser-uses-create-an-element-for-a-token-svg.svg` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/parser/parser-uses-registry-of-owner-document.html` | 9 / 10 |  |
| `custom-elements/parser/serializing-html-fragments-customized-builtins.html` | 0 / 3 |  |
| `custom-elements/parser/xml-parser-custom-element-reparents-during-construction.xhtml` | 0 / 2 |  |
| `custom-elements/parser/xml-parser-customized-builtin-input.xhtml` | 0 / 2 |  |
| `custom-elements/perform-microtask-checkpoint-before-construction-xml-parser.xhtml` | 0 / 1 |  |
| `custom-elements/perform-microtask-checkpoint-before-construction.html` | 0 / 2 |  |
| `custom-elements/pseudo-class-defined-customized-builtins.html` | 0 / 4 | harnais : Uncaught NotSupportedError: les éléments natifs personnalisés ne sont pas pris en charge |
| `custom-elements/pseudo-class-defined.html` | 7 / 24 |  |
| `custom-elements/range-and-constructors.html` | 0 / 2 |  |
| `custom-elements/reaction-enqueued-after-nested-reactions-customized-builtins.html` | 0 / 1 |  |
| `custom-elements/reaction-order-with-nested-reactions.html` | 0 / 1 |  |
| `custom-elements/reaction-timing.html` | 2 / 3 |  |
| `custom-elements/reactions/Animation.html` | 0 / 3 |  |
| `custom-elements/reactions/AriaMixin-element-attributes.html` | 0 / 16 |  |
| `custom-elements/reactions/AriaMixin-string-attributes.html` | 0 / 80 |  |
| `custom-elements/reactions/AriaMixin-string-attributes.tentative.html` | 0 / 8 |  |
| `custom-elements/reactions/CSSStyleDeclaration.html` | 0 / 30 |  |
| `custom-elements/reactions/DOMStringMap.html` | 7 / 8 |  |
| `custom-elements/reactions/DOMTokenList.html` | 16 / 19 |  |
| `custom-elements/reactions/Document.html` | 3 / 12 |  |
| `custom-elements/reactions/Element.html` | 45 / 47 |  |
| `custom-elements/reactions/ElementContentEditable.html` | 0 / 2 |  |
| `custom-elements/reactions/HTMLAnchorElement.html` | 0 / 1 |  |
| `custom-elements/reactions/HTMLElement.html` | 9 / 22 |  |
| `custom-elements/reactions/HTMLOptionElement.html` | 1 / 2 |  |
| `custom-elements/reactions/HTMLOptionsCollection.html` | 0 / 6 |  |
| `custom-elements/reactions/HTMLOutputElement.html` | 0 / 2 |  |
| `custom-elements/reactions/HTMLSelectElement.html` | 1 / 7 |  |
| `custom-elements/reactions/HTMLTableElement.html` | 0 / 10 |  |
| `custom-elements/reactions/HTMLTableRowElement.html` | 0 / 1 |  |
| `custom-elements/reactions/HTMLTableSectionElement.html` | 0 / 2 |  |
| `custom-elements/reactions/HTMLTitleElement.html` | 0 / 1 |  |
| `custom-elements/reactions/Node.html` | 11 / 14 |  |
| `custom-elements/reactions/Range.html` | 6 / 10 |  |
| `custom-elements/reactions/ShadowRoot.html` | 0 / 3 |  |
| `custom-elements/reactions/customized-builtins/HTMLAreaElement.html` | 0 / 16 |  |
| `custom-elements/reactions/customized-builtins/HTMLBaseElement.html` | 0 / 4 |  |
| `custom-elements/reactions/customized-builtins/HTMLButtonElement.html` | 0 / 20 |  |
| `custom-elements/reactions/customized-builtins/HTMLCanvasElement.html` | 0 / 4 |  |
| `custom-elements/reactions/customized-builtins/HTMLDataElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLDetailsElement.html` | 0 / 2 |  |
| `custom-elements/reactions/customized-builtins/HTMLEmbedElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLFieldSetElement.html` | 0 / 4 |  |
| `custom-elements/reactions/customized-builtins/HTMLImageElement.html` | 0 / 22 |  |
| `custom-elements/reactions/customized-builtins/HTMLLIElement.html` | 0 / 6 |  |
| `custom-elements/reactions/customized-builtins/HTMLLabelElement.html` | 0 / 2 |  |
| `custom-elements/reactions/customized-builtins/HTMLMapElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLMediaElement.html` | 0 / 28 |  |
| `custom-elements/reactions/customized-builtins/HTMLMetaElement.html` | 0 / 6 |  |
| `custom-elements/reactions/customized-builtins/HTMLMeterElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLModElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLOListElement.html` | 0 / 6 |  |
| `custom-elements/reactions/customized-builtins/HTMLOptGroupElement.html` | 0 / 4 |  |
| `custom-elements/reactions/customized-builtins/HTMLParamElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLProgressElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLQuoteElement.html` | 0 / 4 |  |
| `custom-elements/reactions/customized-builtins/HTMLSlotElement.html` | 0 / 2 |  |
| `custom-elements/reactions/customized-builtins/HTMLSourceElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLStyleElement.html` | 0 / 2 |  |
| `custom-elements/reactions/customized-builtins/HTMLTableCellElement.html` | 0 / 16 |  |
| `custom-elements/reactions/customized-builtins/HTMLTableColElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/reactions/customized-builtins/HTMLTimeElement.html` | 0 / 2 |  |
| `custom-elements/registries/Construct.html` | 0 / 3 | harnais : Uncaught TypeError: le constructeur de <d-e> a rendu un autre objet |
| `custom-elements/registries/CustomElementRegistry-define.html` | 1 / 3 |  |
| `custom-elements/registries/CustomElementRegistry-initialize.html` | 0 / 13 |  |
| `custom-elements/registries/CustomElementRegistry-multi-register.html` | 0 / 2 |  |
| `custom-elements/registries/CustomElementRegistry-upgrade.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/registries/Document-createElement.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/registries/Document-createElementNS.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/registries/Document-customElementRegistry.html` | 0 / 4 |  |
| `custom-elements/registries/Document-importNode-cross-document.window.js` | 0 / 15 | harnais : Test named 'Cloning with global registry' specified 1 'cleanup' function, and 1 failed. |
| `custom-elements/registries/Document-importNode-explicit-registry.window.js` | 0 / 4 |  |
| `custom-elements/registries/Document-importNode.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/registries/Element-attachShadow-disabled-shadow.window.js` | 2 / 7 |  |
| `custom-elements/registries/Element-customElementRegistry-exceptions.html` | 0 / 3 |  |
| `custom-elements/registries/Element-customElementRegistry.html` | 0 / 11 |  |
| `custom-elements/registries/Element-innerHTML.html` | 0 / 12 |  |
| `custom-elements/registries/Node-cloneNode.html` | 0 / 2 |  |
| `custom-elements/registries/ShadowRoot-init-customElementRegistry.html` | 0 / 13 |  |
| `custom-elements/registries/ShadowRoot-init-declarative.html` | 0 / 3 |  |
| `custom-elements/registries/ShadowRoot-innerHTML.html` | 0 / 4 |  |
| `custom-elements/registries/adoption-before-upgrade.window.js` | 0 / 5 |  |
| `custom-elements/registries/adoption-global-registry.window.js` | 0 / 17 |  |
| `custom-elements/registries/adoption-inherited-scoped-registry.window.js` | 0 / 14 |  |
| `custom-elements/registries/adoption-null-registry-element.window.js` | 0 / 3 |  |
| `custom-elements/registries/adoption-null-registry-shadow-root.window.js` | 0 / 7 |  |
| `custom-elements/registries/adoption.window.js` | 0 / 36 | harnais : Test named 'Adoption with global registry' specified 1 'cleanup' function, and 1 failed. |
| `custom-elements/registries/constructor-direct-call-fallback-registry.window.js` | 1 / 2 | harnais : Uncaught TypeError: le constructeur de <scoped-element-2> a rendu un autre objet |
| `custom-elements/registries/constructor-from-another-window.window.js` | 1 / 3 |  |
| `custom-elements/registries/constructor-reentry-createElement.window.js` | 1 / 4 |  |
| `custom-elements/registries/constructor-reentry-with-different-definition.html` | 0 / 4 |  |
| `custom-elements/registries/define.html` | 55 / 70 |  |
| `custom-elements/registries/element-mutation-null-registry-removal.html` | 0 / 2 |  |
| `custom-elements/registries/element-mutation.html` | 0 / 15 |  |
| `custom-elements/registries/global-registry-access-timing.window.js` | 0 / 16 |  |
| `custom-elements/registries/global.window.js` | 0 / 5 |  |
| `custom-elements/registries/initial-about-blank.window.js` | 0 / 4 |  |
| `custom-elements/registries/parser-scoped-registry-will-execute-script.html` | 0 / 3 |  |
| `custom-elements/registries/per-document.html` | 2 / 4 |  |
| `custom-elements/registries/pseudo-class-defined.window.js` | 0 / 3 |  |
| `custom-elements/registries/scoped-custom-element-registry-customelementregistry-attribute-in-xhtml.xhtml` | 0 / 4 |  |
| `custom-elements/registries/scoped-custom-element-registry-customelementregistry-attribute-keep-null-in-xhtml.xhtml` | 0 / 3 |  |
| `custom-elements/registries/scoped-custom-element-registry-customelementregistry-attribute-keep-null.html` | 0 / 19 |  |
| `custom-elements/registries/scoped-custom-element-registry-customelementregistry-attribute.html` | 0 / 23 |  |
| `custom-elements/registries/scoped-custom-element-registry-serialization.html` | 1 / 25 |  |
| `custom-elements/registries/scoped-custom-element-registry-xml-serialization-in-xhtml.xhtml` | 8 / 32 |  |
| `custom-elements/registries/scoped-custom-element-registry-xml-serialization.html` | 5 / 26 |  |
| `custom-elements/registries/scoped-registry-append.html` | 0 / 17 |  |
| `custom-elements/registries/scoped-registry-define-upgrade-criteria.html` | 6 / 14 | harnais : Test named 'Adding definition to scoped registry affects associated shadow roots in other frame trees' specified 1 'clea |
| `custom-elements/registries/scoped-registry-define-upgrade-order.html` | 3 / 7 |  |
| `custom-elements/registries/scoped-registry-effective-global-registry.html` | 0 / 66 |  |
| `custom-elements/registries/scoped-registry-foreign-elements.window.js` | 0 / 7 |  |
| `custom-elements/registries/scoped-registry-initialize-upgrades.html` | 0 / 12 |  |
| `custom-elements/registries/scoped-registry-initialize.html` | 0 / 27 |  |
| `custom-elements/registries/scoped-registry-registry-define-get-etc.html` | 2 / 7 |  |
| `custom-elements/registries/template.window.js` | 0 / 10 |  |
| `custom-elements/registries/upgrade.html` | 3 / 5 |  |
| `custom-elements/registries/valid-custom-element-names.html` | 2059 / 2371 |  |
| `custom-elements/shadow-descendant-lifecycle-order.html` | 0 / 2 |  |
| `custom-elements/state/ElementInternals-states.html` | 0 / 4 |  |
| `custom-elements/state/state-css-selector-invalidation.html` | 0 / 6 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/state/state-css-selector-nth-of.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/state/state-css-selector-shadow-dom.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/state/state-css-selector.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `custom-elements/state/state-pseudo-class.html` | 2 / 8 |  |
| `custom-elements/throw-on-dynamic-markup-insertion-counter-construct-xml-parser.xhtml` | 0 / 11 |  |
| `custom-elements/throw-on-dynamic-markup-insertion-counter-construct.html` | 0 / 11 | harnais : délai du harnais dépassé |
| `custom-elements/throw-on-dynamic-markup-insertion-counter-cross-document.html` | 8 / 24 |  |
| `custom-elements/throw-on-dynamic-markup-insertion-counter-reactions-xml-parser.xhtml` | 0 / 11 |  |
| `custom-elements/throw-on-dynamic-markup-insertion-counter-reactions.html` | 0 / 11 |  |
| `custom-elements/upgrading.html` | 19 / 28 | harnais : délai du harnais dépassé |
| `custom-elements/upgrading/Document-importNode-customized-builtins.html` | 0 / 2 |  |
| `custom-elements/upgrading/Document-importNode.html` | 0 / 2 |  |
| `custom-elements/upgrading/Node-cloneNode-customized-builtins.html` | 0 / 1 |  |
| `custom-elements/upgrading/Node-cloneNode.html` | 1 / 13 |  |
| `custom-elements/upgrading/upgrade-custom-element-error-event.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `custom-elements/upgrading/upgrading-parser-created-element.html` | 5 / 6 |  |
| `shadow-dom/Document-caretPositionFromPoint-input-type-change.tentative.html` | 0 / 1 |  |
| `shadow-dom/Document-caretPositionFromPoint.tentative.html` | 1 / 14 |  |
| `shadow-dom/Document-prototype-adoptNode.html` | 0 / 2 |  |
| `shadow-dom/Document-prototype-currentScript.html` | 6 / 8 |  |
| `shadow-dom/Document-prototype-importNode.html` | 0 / 2 |  |
| `shadow-dom/DocumentOrShadowRoot-prototype-elementFromPoint.html` | 0 / 41 |  |
| `shadow-dom/Element-interface-attachShadow-custom-element.html` | 3 / 5 |  |
| `shadow-dom/Element-interface-attachShadow.html` | 5 / 6 |  |
| `shadow-dom/Extensions-to-Event-Interface.html` | 9 / 16 |  |
| `shadow-dom/HTMLSlotElement-interface.html` | 13 / 18 |  |
| `shadow-dom/HighlightRegistry-highlightsFromPoint.html` | 0 / 4 |  |
| `shadow-dom/MouseEvent-prototype-offsetX-offsetY.html` | 1 / 3 |  |
| `shadow-dom/Node-prototype-cloneNode.html` | 2 / 4 |  |
| `shadow-dom/ShadowRoot-interface.html` | 8 / 12 |  |
| `shadow-dom/Slottable-mixin.html` | 3 / 4 |  |
| `shadow-dom/accesskey.tentative.html` | 0 / 2 | harnais : délai du harnais dépassé |
| `shadow-dom/assign-slottables-after-removing-shadow-tree-from-document.html` | 0 / 1 |  |
| `shadow-dom/attach-shadow-non-html-namespace.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/capturing-and-bubbling-event-listeners-across-shadow-trees.html` | 1 / 5 |  |
| `shadow-dom/declarative/declarative-after-attachshadow.html` | 0 / 1 |  |
| `shadow-dom/declarative/declarative-shadow-dom-attachment.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/declarative-shadow-dom-available-to-element-internals.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `shadow-dom/declarative/declarative-shadow-dom-basic.html` | 2 / 22 |  |
| `shadow-dom/declarative/declarative-shadow-dom-repeats-slot-assignment.html` | 0 / 2 |  |
| `shadow-dom/declarative/declarative-shadow-dom-repeats.html` | 0 / 3 |  |
| `shadow-dom/declarative/declarative-shadow-dom-serialization.html` | 0 / 2 |  |
| `shadow-dom/declarative/declarative-shadow-dom-slot-assignment-serialization.html` | 0 / 3 |  |
| `shadow-dom/declarative/declarative-shadow-dom-slot-assignment.html` | 0 / 8 |  |
| `shadow-dom/declarative/declarative-shadow-dom-write-to-iframe.html` | 0 / 1 |  |
| `shadow-dom/declarative/declarative-with-disabled-shadow.html` | 0 / 1 |  |
| `shadow-dom/declarative/gethtml-ordering.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/gethtml.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/innerhtml-before-closing-tag.html` | 0 / 1 |  |
| `shadow-dom/declarative/innerhtml-on-ordinary-template.html` | 0 / 1 |  |
| `shadow-dom/declarative/move-template-before-closing-tag.html` | 2 / 3 |  |
| `shadow-dom/declarative/script-access.html` | 1 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-disconnect-iframe.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-disconnect.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-duplicate-bare-specifier.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-duplicate-importmap.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-duplicate.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-failure.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-clear.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-insertrule.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-reinsert-same.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-reinsert-swap.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-remove-middle.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-mutation-replacesync.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-ordering.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch-shared.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-async-fetch.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-basic.html` | 0 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-clonenode-async-fetch.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-clonenode.html` | 0 / 13 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-fetched-module.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-idl-absent-and-empty.html` | 1 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-idl-feature-detection.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-idl-reflection.html` | 0 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-invalid-specifier.html` | 0 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-async.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-basic.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-failure.html` | 0 / 2 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-identity.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-nested.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-ordering.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-modulepreload-shared.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-multiple.html` | 0 / 2 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-nested-async.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-nested-sync.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-placeholder-identity.html` | 0 / 1 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-same-document.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-serialization.html` | 0 / 4 |  |
| `shadow-dom/declarative/tentative/shadowrootadoptedstylesheets/shadowrootadoptedstylesheets-svg-use.html` | 0 / 2 |  |
| `shadow-dom/dragenter-related-target.html` | 0 / 1 |  |
| `shadow-dom/dragleave-related-target.html` | 0 / 1 |  |
| `shadow-dom/event-composed-path-after-dom-mutation.html` | 1 / 2 | harnais : délai du harnais dépassé |
| `shadow-dom/event-composed-path-with-related-target.html` | 2 / 13 |  |
| `shadow-dom/event-composed-path.html` | 1 / 11 |  |
| `shadow-dom/event-composed.html` | 2 / 9 |  |
| `shadow-dom/event-dispatch-order.tentative.html` | 0 / 1 |  |
| `shadow-dom/event-post-dispatch-listenerless.html` | 2 / 3 |  |
| `shadow-dom/event-post-dispatch-no-listeners.html` | 3 / 5 |  |
| `shadow-dom/event-post-dispatch.html` | 5 / 16 |  |
| `shadow-dom/event-target-during-activation-behavior.html` | 3 / 8 |  |
| `shadow-dom/event-with-related-target.html` | 0 / 18 |  |
| `shadow-dom/execcommand-insertList-in-shadow.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/delegatesFocus-highlight-sibling.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-radio-group-shadow-roots.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-fallback-default-tabindex.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-fallback.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-nested-2levels.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-nested-delegatesFocus.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-nested-fallback.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-nested.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-shadow-in-fallback.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-shadow-in-slot.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slot-with-tabindex.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-slots.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-web-component-radio.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-navigation-with-delegatesFocus.html` | 4 / 16 |  |
| `shadow-dom/focus-navigation/focus-navigation.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-negative-tabindex-at-end-of-shadow-tree.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/focus-nested-unassignable-slots.html` | 3 / 7 |  |
| `shadow-dom/focus-navigation/focus-reverse-unassigned-slot.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/focus-with-negative-index.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/menu/tentative/focus-menu-elements.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/carousel-grid-order.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/flex-flow.html` | 0 / 4 |  |
| `shadow-dom/focus-navigation/reading-flow/flex-visual-fragmentation.html` | 2 / 3 |  |
| `shadow-dom/focus-navigation/reading-flow/flex-visual-order.html` | 1 / 4 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-auto-flow-reading-order.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-columns-fragmentation.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-columns.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-001.html` | 2 / 3 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-003.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-004.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-007.tentative.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-008.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-010.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-011.tentative.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-013.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-014.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-015.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-016.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-017.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-018.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-019.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-020.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-column-reading-flow-021.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-auto-placement-column-fill-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-auto-placement-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-auto-placement-row-vertical-rl-rtl.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-auto-placement-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dense-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dense-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-descendants-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dynamic-absolute-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dynamic-absolute-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dynamic-fixed-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-dynamic-fixed-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-fragmented-absolute-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-fragmented-absolute-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-fragmented-fixed-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-fragmented-fixed-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-oof-reading-order-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-column-fill-reverse-track-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-column-fill-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-column-track-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-row-fill-reverse-track-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-row-fill-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-row-track-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-auto-placement-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-dense-column-fill-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-dense-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-dense-row-fill-reverse.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-dense-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-fragmented-column.tentative.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-fragmented-row.tentative.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-full-width-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-full-width-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-initial-column-vertical-rl-rtl.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-initial-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-initial-row-vertical-rl-rtl.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-initial-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-negative-margin-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-negative-margin-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-non-focusable-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-non-focusable-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-non-owning-seed-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-non-owning-seed-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-overlapping-column.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-cross-track-reading-flow-spanning-overlapping-row.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-001.tentative.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-002.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-003.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-004.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-005.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-006.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-007.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-008.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-009.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-010.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-lanes-row-reading-flow-011.tentative.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-across-scopes.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-on-shadow-host.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-display-contents.html` | 0 / 3 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-iframe.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-nested-grids.html` | 0 / 3 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-popover.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-position-absolute.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-position-fixed.html` | 0 / 2 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order-with-slots.html` | 0 / 7 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-order.html` | 1 / 4 |  |
| `shadow-dom/focus-navigation/reading-flow/grid-rows.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/simplified-layout.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/reading-flow/source-order-valid.html` | 0 / 5 |  |
| `shadow-dom/focus-navigation/tentative/focus-navigation-scroller-interactive-child.html` | 0 / 1 |  |
| `shadow-dom/focus-navigation/tentative/focus-scroller-layout-update.html` | 0 / 1 |  |
| `shadow-dom/focus/DocumentOrShadowRoot-activeElement.html` | 0 / 6 |  |
| `shadow-dom/focus/blur-on-shadow-host-delegatesFocus.html` | 1 / 2 |  |
| `shadow-dom/focus/click-focus-delegatesFocus-click.html` | 2 / 6 | harnais : délai du harnais dépassé |
| `shadow-dom/focus/click-focus-delegatesFocus-tabindex-varies.html` | 0 / 1 |  |
| `shadow-dom/focus/click-focus-delegatesFocus-tabindex-zero.html` | 0 / 1 |  |
| `shadow-dom/focus/click-focus-slot-ancestor.html` | 0 / 3 | harnais : délai du harnais dépassé |
| `shadow-dom/focus/delegatesFocus-tabindex-change.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-autofocus.html` | 1 / 5 |  |
| `shadow-dom/focus/focus-click-on-shadow-host.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-delegatesFocus-display-contents.html` | 0 / 0 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `shadow-dom/focus/focus-method-delegatesFocus.html` | 2 / 15 |  |
| `shadow-dom/focus/focus-method-with-delegatesFocus.html` | 5 / 8 |  |
| `shadow-dom/focus/focus-pseudo-matches-on-shadow-host.html` | 8 / 20 |  |
| `shadow-dom/focus/focus-scroll-under-delegatesFocus.html` | 0 / 1 | harnais : délai du harnais dépassé |
| `shadow-dom/focus/focus-selector-delegatesFocus.html` | 4 / 12 |  |
| `shadow-dom/focus/focus-shadowhost-display-none.html` | 0 / 2 |  |
| `shadow-dom/focus/focus-slot-box-generated-tabindex-0.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tab-on-shadow-host.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-negative-delegatesFocus.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-negative.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-slot-one.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-varying-delegatesFocus.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-varying-tabindex-2.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-varying-tabindex-3.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-varying-tabindex.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-delegatesFocus.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-host-negative.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-host-not-set-scrollable.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-host-not-set.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-host-one.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero-host-scrollable.html` | 0 / 1 |  |
| `shadow-dom/focus/focus-tabindex-order-shadow-zero.html` | 0 / 1 |  |
| `shadow-dom/focus/text-selection-with-delegatesFocus-on-slotted-content.html` | 0 / 1 |  |
| `shadow-dom/focus/text-selection-with-delegatesFocus-text-control.html` | 0 / 1 |  |
| `shadow-dom/focus/text-selection-with-delegatesFocus.html` | 0 / 2 |  |
| `shadow-dom/form-control-form-attribute.html` | 1 / 3 |  |
| `shadow-dom/imperative-slot-api-cross-shadow-root.html` | 0 / 2 |  |
| `shadow-dom/imperative-slot-api-disconnected.html` | 0 / 1 |  |
| `shadow-dom/imperative-slot-api-slotchange.html` | 0 / 13 |  |
| `shadow-dom/imperative-slot-api.html` | 1 / 16 |  |
| `shadow-dom/imperative-slot-fallback-clear.html` | 0 / 2 |  |
| `shadow-dom/imperative-slot-removed-slot-focused-host-removal.html` | 0 / 4 |  |
| `shadow-dom/imperative-slot-reorder-after-removal.html` | 0 / 1 |  |
| `shadow-dom/innerHTML-setter.xhtml` | 2 / 4 |  |
| `shadow-dom/input-element-list.html` | 0 / 2 |  |
| `shadow-dom/leaktests/html-collection.html` | 6 / 9 |  |
| `shadow-dom/leaktests/selection.html` | 0 / 1 |  |
| `shadow-dom/leaktests/window-frames.html` | 0 / 1 |  |
| `shadow-dom/manual-slot-assignment-with-details.html` | 0 / 1 |  |
| `shadow-dom/offsetParent-across-shadow-boundaries.html` | 18 / 22 |  |
| `shadow-dom/pointer-event-retargeting-leak.https.html` | 2 / 16 | harnais : Uncaught TypeError: undefined n'est pas une fonction |
| `shadow-dom/reference-target/tentative/aria-labelledby.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/reference-target/tentative/commandfor.html` | 0 / 3 |  |
| `shadow-dom/reference-target/tentative/dom-mutation.html` | 0 / 15 |  |
| `shadow-dom/reference-target/tentative/event-path.html` | 0 / 24 | harnais : Uncaught { message: 'assert_true: ToggleEvent with source should be composed expected true got false', stack: 'Error' } |
| `shadow-dom/reference-target/tentative/form.html` | 0 / 8 | harnais : Uncaught TypeError: .attachInternals n'est pas une fonction (c'est undefined) |
| `shadow-dom/reference-target/tentative/gethtml-serialization.html` | 0 / 4 |  |
| `shadow-dom/reference-target/tentative/interestfor.tentative.html` | 0 / 3 |  |
| `shadow-dom/reference-target/tentative/label-descendant-dynamic-updates.html` | 0 / 18 |  |
| `shadow-dom/reference-target/tentative/label-descendant.html` | 0 / 8 |  |
| `shadow-dom/reference-target/tentative/label-for.html` | 0 / 14 |  |
| `shadow-dom/reference-target/tentative/label-lifetime.html` | 0 / 3 |  |
| `shadow-dom/reference-target/tentative/popovertarget.html` | 0 / 3 |  |
| `shadow-dom/reference-target/tentative/property-reflection-idl-setters.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/reference-target/tentative/property-reflection-imperative-setup.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/reference-target/tentative/property-reflection.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/reference-target/tentative/reference-target-basics.html` | 0 / 6 |  |
| `shadow-dom/reference-target/tentative/shadowrootreferencetarget-idl-reflection.html` | 0 / 5 |  |
| `shadow-dom/retarget-cross-document-shadow-root.html` | 0 / 6 |  |
| `shadow-dom/scroll-restore-shadow.html` | 0 / 1 |  |
| `shadow-dom/scroll-to-the-fragment-in-shadow-tree.html` | 4 / 10 |  |
| `shadow-dom/shadow-root-clonable.html` | 3 / 6 |  |
| `shadow-dom/slot-moved-across-documents-style-recalc.html` | 2 / 3 |  |
| `shadow-dom/slotchange-event.html` | 6 / 32 | harnais : Uncaught { message: 'assert_equals: slotchange must not be fired on a slot element if the assigned nodes changed after t |
| `shadow-dom/slotchange.html` | 9 / 17 | harnais : délai du harnais dépassé |
| `shadow-dom/slots-fallback-in-document.html` | 1 / 2 |  |
| `shadow-dom/slots-fallback.html` | 6 / 13 |  |
| `shadow-dom/slots.html` | 12 / 26 |  |
| `shadow-dom/touch-event-retargeting-leak.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/extensions-to-element-interface/attributes/test-006.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/extensions-to-element-interface/methods/test-001.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/extensions-to-element-interface/methods/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/activeElement-confirm-return-null.html` | 0 / 3 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-007.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-009.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-010.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-011.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-012.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-attributes/test-013.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods/test-001.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods/test-004.html` | 0 / 1 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods/test-006.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods/test-007.html` | 0 / 2 |  |
| `shadow-dom/untriaged/elements-and-dom-objects/shadowroot-object/shadowroot-methods/test-010.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/event-dispatch/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/event-dispatch/test-003.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/event-retargeting/test-003.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/retargeting-focus-events/test-001.html` | 0 / 6 |  |
| `shadow-dom/untriaged/events/retargeting-focus-events/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/retargeting-focus-events/test-003.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/retargeting-relatedtarget/test-001.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/retargeting-relatedtarget/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/events/retargeting-relatedtarget/test-003.html` | 0 / 1 |  |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/html-forms/test-001.html` | 0 / 2 |  |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/html-forms/test-002.html` | 0 / 3 |  |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/html-forms/test-003.html` | 0 / 1 |  |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/inert-html-elements/test-001.html` | 0 / 1 |  |
| `shadow-dom/untriaged/html-elements-in-shadow-trees/inert-html-elements/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/dom-tree-accessors-001.html` | 1 / 14 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/ownerdocument-001.html` | 1 / 6 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/ownerdocument-002.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/test-005.html` | 0 / 2 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/test-007.html` | 0 / 2 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/test-009.html` | 0 / 14 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/test-011.html` | 0 / 1 |  |
| `shadow-dom/untriaged/shadow-trees/upper-boundary-encapsulation/window-named-properties-003.html` | 0 / 0 | harnais : délai du harnais dépassé |
| `shadow-dom/untriaged/styles/test-001.html` | 0 / 2 |  |
| `shadow-dom/untriaged/styles/test-003.html` | 0 / 3 |  |
| `shadow-dom/untriaged/styles/test-005.html` | 0 / 1 |  |
| `shadow-dom/untriaged/styles/test-008.html` | 0 / 1 |  |
| `shadow-dom/untriaged/user-interaction/active-element/test-001.html` | 0 / 1 |  |
| `shadow-dom/untriaged/user-interaction/active-element/test-002.html` | 0 / 1 |  |
| `shadow-dom/untriaged/user-interaction/editing/inheritance-of-content-editable-001.html` | 0 / 3 |  |
| `shadow-dom/untriaged/user-interaction/ranges-and-selections/test-001.html` | 0 / 2 |  |
| `shadow-dom/untriaged/user-interaction/ranges-and-selections/test-002.html` | 0 / 2 |  |
| `shadow-dom/wheel-event-related-target.html` | 0 / 1 |  |
