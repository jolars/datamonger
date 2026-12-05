//! Component selection and axis validation for Biobase ExpressionSet workspaces.
use super::{bad, Data, Object, Reference, Selector};
use crate::{Component, Control, Result, Shape, Values};
use std::collections::HashSet;

pub(super) struct ExpressionSet<'a> {
    assay: &'a Object,
    phenotype: &'a Object,
    features: &'a Object,
    ids: [Vec<String>; 2],
    references: &'a [Reference],
}

impl<'a> ExpressionSet<'a> {
    pub(super) fn new(root: &'a Object, references: &'a [Reference]) -> Result<Self> {
        root.require_s4_class("ExpressionSet")?;
        let assay = root.attribute("assayData")?;
        let metadata = |slot| {
            let annotated = root.attribute(slot)?;
            annotated.require_s4_class("AnnotatedDataFrame")?;
            let data = annotated.attribute("data")?;
            if !data.has_class("data.frame") || !matches!(data.data, Data::List(_)) {
                return Err(bad("ExpressionSet metadata must be a data frame"));
            }
            Ok(data)
        };
        let phenotype = metadata("phenoData")?;
        let features = metadata("featureData")?;
        let exprs = Self::assay_member(assay, references, "exprs")?;
        let ids = exprs.assay_ids()?;
        if ids[0] != features.ids("row.names")? || ids[1] != phenotype.ids("row.names")? {
            return Err(bad("ExpressionSet assay and metadata IDs disagree"));
        }
        Ok(Self {
            assay,
            phenotype,
            features,
            ids,
            references,
        })
    }

    fn assay_member(
        assay: &'a Object,
        references: &'a [Reference],
        name: &str,
    ) -> Result<&'a Object> {
        match assay.data {
            Data::Environment(index) => {
                let Some(Reference::Environment(bindings)) = references.get(index) else {
                    return Err(bad("invalid assay environment reference"));
                };
                bindings
                    .get(name)
                    .ok_or_else(|| bad(&format!("missing assay {name:?}")))
            }
            _ => assay.member(name),
        }
    }

    pub(super) fn component(
        &self,
        selector: &Selector,
        control: &mut dyn Control,
    ) -> Result<Component> {
        match selector.path.as_slice() {
            [_, name] => {
                let assay = Self::assay_member(self.assay, self.references, name)?;
                let rows = self.ids[0].len();
                let columns = self.ids[1].len();
                if name != "exprs" && assay.assay_ids()? != self.ids {
                    return Err(bad("ExpressionSet assay IDs disagree"));
                }
                if let Some(axis) = selector.axis {
                    return Ok(Component {
                        name: selector.name.clone(),
                        shape: Shape::Vector,
                        values: Values::String(self.ids[axis].clone()),
                        valid: vec![true; self.ids[axis].len()],
                    });
                }
                if assay.has_class("data.frame") {
                    return assay.numeric_frame(selector, rows, columns, control);
                }
                let component = assay.component(selector, control)?;
                if component.shape
                    != (Shape::Dense {
                        rows: rows as u64,
                        columns: columns as u64,
                    })
                    || !matches!(component.values, Values::Float64(_) | Values::Int64(_))
                {
                    return Err(bad("ExpressionSet assay must be a numeric matrix"));
                }
                Ok(component)
            }
            [slot, _, name] => {
                let (metadata, axis) = if slot == "phenoData" {
                    (self.phenotype, 1)
                } else {
                    (self.features, 0)
                };
                let component = metadata.member(name)?.component(selector, control)?;
                if component.shape != Shape::Vector
                    || component.values.len() != self.ids[axis].len()
                {
                    return Err(bad("ExpressionSet metadata column has the wrong shape"));
                }
                Ok(component)
            }
            _ => unreachable!("validated ExpressionSet selector"),
        }
    }
}

impl Object {
    fn attribute(&self, name: &str) -> Result<&Self> {
        self.attrs
            .get(name)
            .ok_or_else(|| bad(&format!("missing attribute {name:?}")))
    }

    fn require_s4_class(&self, class: &str) -> Result<()> {
        let package = self
            .attrs
            .get("class")
            .and_then(|value| value.strings("package"));
        if !matches!(self.data, Data::S4)
            || !self.has_class(class)
            || !matches!(package, Some([Some(name)]) if name == "Biobase")
        {
            return Err(bad(&format!("expected Biobase {class}")));
        }
        Ok(())
    }

    fn ids(&self, attr: &str) -> Result<Vec<String>> {
        Self::identifiers(&self.attribute(attr)?.data)
    }

    fn identifiers(data: &Data) -> Result<Vec<String>> {
        if !matches!(data, Data::Strings(_) | Data::DeferredStrings(_)) {
            return Err(bad("ExpressionSet identifiers must be character vectors"));
        }
        let len = data
            .len()
            .filter(|&len| len <= 50_000_000)
            .ok_or_else(|| bad("invalid or oversized identifier vector"))?;
        let identifiers = (0..len)
            .map(|index| {
                data.string_at(index)?
                    .filter(|name| !name.is_empty())
                    .ok_or_else(|| bad("missing or empty ExpressionSet identifier"))
            })
            .collect::<Result<Vec<_>>>()?;
        if identifiers.iter().collect::<HashSet<_>>().len() != len {
            return Err(bad("duplicate ExpressionSet identifier"));
        }
        Ok(identifiers)
    }

    fn assay_ids(&self) -> Result<[Vec<String>; 2]> {
        if self.has_class("data.frame") {
            let rows = self.ids("row.names")?;
            let columns = self.ids("names")?;
            if !matches!(&self.data, Data::List(values)
                if values.len() == columns.len()
                    && values.iter().all(|value| value.data.len() == Some(rows.len())))
            {
                return Err(bad("invalid ExpressionSet assay data frame shape"));
            }
            return Ok([rows, columns]);
        }
        let Some((rows, columns)) = self.dimensions()? else {
            return Err(bad("ExpressionSet assay must be a matrix or data frame"));
        };
        let Data::List(names) = &self.attribute("dimnames")?.data else {
            return Err(bad("invalid ExpressionSet assay dimension names"));
        };
        if names.len() != 2 || rows.checked_mul(columns) != self.data.len() {
            return Err(bad("invalid ExpressionSet assay matrix shape"));
        }
        let row_ids = Self::identifiers(&names[0].data)?;
        let column_ids = Self::identifiers(&names[1].data)?;
        if row_ids.len() != rows || column_ids.len() != columns {
            return Err(bad("invalid ExpressionSet assay identifier count"));
        }
        Ok([row_ids, column_ids])
    }

    fn numeric_frame(
        &self,
        selector: &Selector,
        rows: usize,
        columns: usize,
        control: &mut dyn Control,
    ) -> Result<Component> {
        let Data::List(frame) = &self.data else {
            return Err(bad("invalid ExpressionSet assay data frame"));
        };
        let size = rows
            .checked_mul(columns)
            .ok_or_else(|| bad("oversized assay"))?;
        let mut matrix = Vec::new();
        let mut valid = Vec::new();
        matrix
            .try_reserve_exact(size)
            .map_err(|_| bad("allocation failed"))?;
        valid
            .try_reserve_exact(size)
            .map_err(|_| bad("allocation failed"))?;
        matrix.resize(size, 0.0);
        valid.resize(size, false);
        for (index, column) in frame.iter().enumerate() {
            control.checkpoint()?;
            if !matches!(
                column.data,
                Data::Real(_) | Data::Int(_) | Data::Sequence(_)
            ) || column.attrs.contains_key("class")
            {
                return Err(bad(
                    "ExpressionSet assay data frame must have numeric columns",
                ));
            }
            let values = column.component(selector, control)?;
            if values.shape != Shape::Vector || values.values.len() != rows {
                return Err(bad("invalid ExpressionSet assay column shape"));
            }
            for (row, ok) in values.valid.into_iter().enumerate() {
                let offset = row * columns + index;
                valid[offset] = ok;
                matrix[offset] = match &values.values {
                    Values::Float64(values) => values[row],
                    Values::Int64(values) => values[row] as f64,
                    _ => return Err(bad("ExpressionSet assay column must be numeric")),
                };
            }
        }
        Ok(Component {
            name: selector.name.clone(),
            shape: Shape::Dense {
                rows: rows as u64,
                columns: columns as u64,
            },
            values: Values::Float64(matrix),
            valid,
        })
    }
}
