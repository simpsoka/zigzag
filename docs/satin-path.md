# Satin Path

Satin Path sews a closed outline using stitch directions drawn across it. It uses ZigZag's existing satin generator and stitch settings; the outline, directions, and virtual divisions remain editable artwork.

## Draw and edit

1. Select a closed filled shape and choose **Satin** in the Stitch panel. To draw a new satin outline, choose **Pen (P) › Satin** and press Enter to close it.
2. Press **G** to open the Angle tool. Choose **Stitch Direction** in the toolbar above the canvas and drag across the shape to add a direction. You can place its handles inside or outside the outline. ZigZag finds the intersections when it plans the stitches. Add more directions to steer stitches around a bend.
3. Choose **Virtual Divisions** in the same toolbar to separate sewing regions within the same outline. Drag between edges near the outline. For a hole, a division can connect the outer outline to the inner one. Give each resulting region a direction.
4. Click a guide to select it. Shift-click guides in the current mode to add them to the selection or remove them from it. Switching modes clears the selection. Drag either handle to edit it or drag the middle to move both handles. Double-click a satin with guides to reopen the direction editor. Esc cancels a gesture or returns to Selection.

Stitch directions are solid blue lines. The hollow circle and arrow mark the direction's endpoints. Virtual divisions are dashed magenta lines with diamond endpoints. Use the toolbar to swap, duplicate, or delete the selected guides together. The guide editor uses your configured shortcuts for Reverse Direction, Duplicate, and Delete. Delete and Backspace both work with the default Delete binding.

When ZigZag cannot use the guides, it plans the object as ordinary satin, including its usual fill fallback, and reports the reason in **Issues**. Correct the guide on the canvas and the stitches update. Delete the guides to return to ordinary satin. Undo and redo include guide edits. Saving keeps the outline and guides in the SVG.

## Try the letters

Open [`examples/satin-path-letters.svg`](../examples/satin-path-letters.svg): a tapered **I**, curved **C**, **L** with a virtual division, **S** with changing directions, and **R** with a hole, three divisions, and seven directions. The R's sewing direction keeps its regions in one thread. The paths are independent of installed fonts. [`examples/satin-path.svg`](../examples/satin-path.svg) is a smaller elbow example. [`examples/satin-path-wide.svg`](../examples/satin-path-wide.svg) is an irregular 30 × 60 mm area for trying turning rows and direction edits at a larger scale.

Free direction handles stay in place during direct point edits and corner rounding. Divisions and older edge-bound directions follow the outline. Moving, rotating, mirroring, copying, and scaling a shape carry its guides with it.

Directions must advance along both sides without crossing. Virtual divisions must form a connected sequence of regions. Regions wider than 8 mm use ZigZag's turning rows and follow the authored directions.

The SVG attribute `data-zigzag-satin` stores guides, with free direction handles in the SVG element's coordinate system. ZigZag still reads older guides stored as edge references.
