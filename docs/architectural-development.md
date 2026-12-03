# Architectural development scope

User objective: professional BIM modeling and architectural documentation across walls, doors, windows, dimensions and sheets, using Revit as a workflow reference. Full functional or visual parity has **not** been established. The existing architecture already implements substantial capabilities; presence in the code is not proof of comparable coverage, usability or performance.

## Delivered in this change

- Fine floor plans derive window frame, glazing and mullion profiles from resolved model geometry.
- Existing detail controls, templates, sheets and exports use the shared drawing pipeline.
- Coarse/medium symbols, overhead windows, ceiling plans and custom symbols retain their behavior.

## Work remaining

| Area | Existing foundation | Next acceptance criteria |
|---|---|---|
| Walls | Layers, joins, curved axes, profiles, curtain systems | Validate representative L/T/X junctions, openings near corners, layer cleanup and editing in plan/section/3D against a documented architectural fixture. |
| Doors | Hosted parametric components, single/double swings, hand/facing flips | Detailed jamb and leaf representation with clear symbolic versus modeled states; inventory missing opening operations before extending the model, UI and IFC mapping. |
| Windows | Parametric types, operation symbols, fine profile drawing | Visually review custom profiles and large assemblies, different scales and curved hosts; extend operations only after defining geometry and export semantics. |
| Dimensions | Associative references, driven values, configurable styles | Validate references after moving, mirroring, splitting and deleting hosts; review crowded chains, readable text placement and printed output. |
| Sheets | Viewports, title blocks, schedules, export | Verify coordinated plans, sections and elevations at multiple scales, printable line weights and repeatable output on a complete example project. |
| Interface | Ribbon, browser, property panels, keyboard tools | Walk through an entire Spanish-language modeling/documentation task; address observed interaction gaps with reproducible UI tests. |
| Interoperability and scale | IFC, CAD import/export and shared engine commands | Define supported exchanges explicitly, run round-trip fixtures and measure editing performance on increasing project sizes. Native RVT support is not delivered here. |

Each future stage needs an engine-accessible operation where applicable, automated verification, and visual review of the affected drawings. These are outstanding stages, not completed features or a claim of exhaustive Revit coverage.

## Mis Planos 0.13.1: targeted workflow comparison

Public references reviewed on 2026-12-02:
- [Autodesk flip controls](https://help.autodesk.com/cloudhelp/2025/ENU/RevitLT-GetStarted/files/GUID-0B88E1B2-37D2-4008-A2B4-50C35F1DB147.htm)
- [Autodesk Spacebar behavior](https://help.autodesk.com/cloudhelp/2022/ENU/Revit-GetStarted/files/GUID-564F9709-24F3-4E76-842A-1A3CAA3B50E9.htm)
- [Autodesk double-click configuration](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Customize/files/GUID-C25E7343-0E12-4578-BB1F-77E4551109CA.htm)

Observed gaps in this codebase addressed in this release: no Create Similar command; no on-object hand/facing arrows in plans; Space toggled only facing; no general model double-click editor dispatch. Existing engine commands and editors are reused. Wall orientation reversal was already implemented and gains an on-object control.

Remaining differences: configurable double-click actions by category; flip arrows in 3D; complete instance-parameter propagation for Create Similar; wider door operation catalog; further visual review of annotation-heavy sheets and large-project performance. The renderer enhancement requested by the user is explicitly deferred. No complete Revit parity is claimed.

Two pre-existing local macOS crash reports (2026-12-02 09:47 and 10:45) show AppKit Touch Bar observer removal in the native stack. The AccessKit patch targets that known signature; successful tests cannot guarantee absence of all other crashes.

## 0.13.2 observed usability corrections

Native inspection found opaque flip buttons covering drawing content and a door
tag. Controls now use two distinct opposing arrows on transparent paper, with
clearance from jambs and tag bounds. Independent flips are also available in the
selection context menu, including 3D selections. This follows the documented
[door orientation workflow](https://help.autodesk.com/cloudhelp/2022/ENU/Revit-ArchDesign/files/GUID-ED3765CA-7876-4716-8AB3-7482810BC775.htm)
and [control semantics](https://help.autodesk.com/cloudhelp/2026/ENU/RevitLT-Customize/files/GUID-4AF18AA1-E16F-46A6-81B9-3CA1E8094F46.htm).
The glyph is drawn locally with the application's existing palette, not imported
Autodesk artwork. This is a targeted usability improvement, not complete product parity.

## 0.13.4: model review and coordinated documentation

The review tools now support discipline/category pairs, storeys and permanent
view visibility. Quantity results can be broken down by material and category.
Sheet copying preserves placement and detail annotations, and routes same-sheet
section, elevation and callout references to the appropriate copies. Sheet sets
export to one vector PDF while preserving mixed page sizes. Creating a similar
wall can carry its structural intent and adapt a top constraint to the new storey.

Next acceptance criteria:

- **Constraints**: verify dimensions and hosted elements through a multi-storey
  modeling and revision workflow, including work with linked top levels and
  joins on straight and curved walls.
- **Interoperability**: document IFC round-trip results on the architectural
  fixture with explicit checks for openings, layered walls, spatial placement
  and stable element identifiers.
- **Scale**: measure editing, view generation and coordination queries over a
  multi-disciplinary project with dense overlaps, imported geometry and several
  sheets. Regular wall arrays only exercise a subset of that workload.

An IFC4 round trip of `examples/casa_simples.ccad` reproduced two levels,
five walls, two doors, four windows, one floor, one roof, two rooms, two columns
and one beam in their native categories. The stair and railing returned as
generic components, which identifies a concrete gap for a parametric round trip.
This check measured category recovery; it did not compare all dimensions,
materials, placements or identifiers.
