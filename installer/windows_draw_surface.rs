    fn draw_surfaces(&mut self, surfaces: &[PaintSurface]) -> Result<()> {
        for surface in surfaces {
            let frame = &surface.frame;
            if frame.device != self.devices.device {
                // A scene recorded before device recovery cannot bind its old view.
                continue;
            }
            let sprite = PolychromeSprite {
                order: surface.order,
                pad: 0,
                grayscale: false,
                opacity: surface.opacity,
                bounds: surface.bounds,
                corner_radii: Default::default(),
                content_mask: surface.content_mask.clone(),
                // The shader uses tile bounds to compute UVs. A video occupies
                // the entire resource and never allocates an atlas entry.
                tile: AtlasTile {
                    texture_id: AtlasTextureId { index: 0, kind: AtlasTextureKind::Polychrome },
                    tile_id: TileId(0), padding: 0,
                    bounds: Bounds::new(Default::default(), frame.size()),
                },
            };
            self.pipelines.poly_sprites.update_buffer(
                &self.devices.device, &self.devices.device_context, &[sprite],
            )?;
            self.pipelines.poly_sprites.draw_with_texture(
                &self.devices.device_context, &[Some(frame.view.clone())],
                &self.resources.viewport, &self.globals.global_params_buffer,
                &self.globals.sampler, 1,
            )?;
        }
        Ok(())
    }
