# Satin Path

Satin Path sews a closed outline using stitch directions drawn across it. It uses ZigZag's existing satin generator and stitch settings; the outline, directions, and virtual divisions remain editable artwork.

## Draw and edit

1. Choose **Pen (P) › Satin Path**, draw an outline, and press Enter to close it. You can also select a filled shape, choose **Satin** in the Stitch panel, and switch **Mode** to **Satin Path**. The mode control is the first Satin setting.
2. Choose **Stitch Direction** and drag from one edge to another. The outline has no satin stitches until each region has a direction. Add more directions to steer stitches around a bend. A gesture can begin up to 22 screen points inside or outside the edge.
3. Choose **Virtual Divisions** to separate sewing regions within the same outline. These guides do not create objects or new outlines. Each resulting region needs a stitch direction. For a hole, a division can connect the outer outline to the inner one.
4. Click a guide to select it. Drag either endpoint to edit it or drag its middle to move both endpoints. The Stitch panel has wide buttons for both guide tools, with their counts and active state; the contextual canvas bar offers the same tools. Double-click a selected Satin Path shape to edit directions on the canvas. Esc cancels a gesture or returns to Selection.

Stitch directions are solid blue lines. The hollow circle is **Start** and the arrow points toward **End**. Hovering or selecting a direction labels both endpoints. These labels describe the crosswise guide, not the object's sewing entry and exit. Virtual divisions are dashed magenta lines with diamond endpoints. After stitches are generated, guides appear only in their corresponding editor; while generation is pending or invalid, they remain visible to help with editing.

Stitches are regenerated when the guides form valid regions. The toolbar can swap a selected guide's ends, duplicate it, or delete it; Delete/Backspace also deletes the selected guide. Saving stores the outline and guides in the SVG. Undo and redo include completed guide gestures. Switching back to automatic Satin removes the authored guides and can be undone.

## Try the letters

Open [`examples/satin-path-letters.svg`](../examples/satin-path-letters.svg): a tapered **I**, curved **C**, **L** with a virtual division, **S** with changing directions, and **R** with a hole, three divisions, and seven directions. The R's sewing direction keeps its regions in one thread. The paths are independent of installed fonts. [`examples/satin-path.svg`](../examples/satin-path.svg) is a smaller elbow example. [`examples/satin-path-wide.svg`](../examples/satin-path-wide.svg) is an irregular 30 × 60 mm area for trying turning rows and direction edits at a larger scale.

Round Corners and the native corner controls reproject guide endpoints onto the rounded outline. A cancelled corner preview or Undo restores both outline and guides. Moving, rotating, mirroring, and scaling preserve guide positions.

## Scope

Directions must advance along both sides without crossing. Virtual divisions must form a connected sequence of regions; ambiguous decomposition and stitches that would leave a region are rejected. The example R demonstrates one bridged hole, not automatic decomposition of arbitrary lettering with holes. Branching, automatic breakup, variable density per direction, elastic satin, complex satin, and new underlay are outside this mode. Satin Path uses the existing satin styles, spacing, pull compensation, and underlay. Regions wider than 8 mm use ZigZag's turning rows, following their authored directions, so large areas do not rely on long satin stitches.

Topology-changing commands that cannot safely remap guides block them until **Reset satin controls** is used. The Fill Angle and Knife tools keep their existing behavior and shortcuts. Normal Satin remains independent and continues using its automatic rails and breakup.

The SVG attribute `data-zigzag-satin` stores versioned direction and division beads. Derived rails and stitches are not persisted as authorial geometry.
