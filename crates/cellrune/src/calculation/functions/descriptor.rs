use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::super::sheet_span::SheetSpanPolicy;
use super::super::value::ErrorKind;
use super::contract::CallContract;
use super::kernel::{
    AggregateFunction, ArrayEvaluator, ArrayFunction, CombinatoricsFunction, DatabaseFunction,
    DateAdditionalFunction, DateFunction, DistributionFunction, DynamicArrayFunction,
    DynamicFunction, EngineeringFunction, Evaluator, FinancialAdditionalFunction,
    FinancialFunction, FixedIncomeFunction, GroupedArrayFunction, GroupedFunction,
    InformationFunction, LegacyArrayFunction, LegacyFunction, LogicalFunction, LookupFunction,
    MathFunction, ModernTextArrayFunction, ModernTextFunction, OrderStatisticFunction,
    RegressionFunction, RomanFunction, SelectionFunction, StatisticalAdditionalFunction,
    StatisticalFunction, SumOfSquaresFunction, TextAdditionalFunction, TextFunction,
    TrigonometryFunction,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct FunctionId(&'static str);

impl FunctionId {
    const fn new(canonical_name: &'static str) -> Self {
        Self(canonical_name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::calculation) struct BuiltinCallable(FunctionId);

impl BuiltinCallable {
    pub(in crate::calculation) const fn canonical_name(self) -> &'static str {
        self.0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum AggregateCallableCapability {
    Unary,
    Relative,
}

impl AggregateCallableCapability {
    pub(in crate::calculation) const fn argument_count(self) -> usize {
        match self {
            Self::Unary => 1,
            Self::Relative => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum FunctionResultKind {
    Scalar,
    Array,
    Reference,
    ReferenceOrArray,
    Callable,
    Contextual,
}

impl FunctionResultKind {
    pub(in crate::calculation) const fn returns_reference(self) -> bool {
        matches!(self, Self::Reference | Self::ReferenceOrArray)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AliasAdapter {
    Canonical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FunctionAlias {
    name: &'static str,
    adapter: AliasAdapter,
    official: bool,
}

impl FunctionAlias {
    const fn official(name: &'static str) -> Self {
        Self {
            name,
            adapter: AliasAdapter::Canonical,
            official: true,
        }
    }

    pub(super) const fn name(self) -> &'static str {
        self.name
    }

    pub(super) const fn adapter(self) -> AliasAdapter {
        self.adapter
    }

    pub(super) const fn is_official(self) -> bool {
        self.official
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum Volatility {
    None,
    Today,
    Now,
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum DynamicReferenceKind {
    Indirect,
    Offset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum ReferenceMetadataKind {
    Predicate,
    FormulaPredicate,
    FormulaText,
    SheetIndex,
    SheetCount,
    AreaCount,
    /// Where a reference is and its shape: `ROW`, `COLUMN`, `ROWS`, and `COLUMNS`.
    Geometry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum DependencyKind {
    Standard,
    ReferenceMetadataOnly(ReferenceMetadataKind),
    DynamicReference(DynamicReferenceKind),
    ResizedCriteriaValueRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CompatibilityVersion {
    Baseline,
    V0_1_9,
    V0_1_10,
    V0_1_11,
    V0_1_12,
    V0_1_13,
    V0_1_14,
    V0_1_15,
    V0_1_16,
    V0_1_20,
    V0_1_22,
    V0_1_26,
    V0_1_27,
    V0_2_2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StoragePrefixPolicy {
    ExcelNamespaces,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FunctionDescriptor {
    id: FunctionId,
    canonical_name: &'static str,
    aliases: &'static [FunctionAlias],
    evaluator: Evaluator,
    array_evaluator: Option<ArrayEvaluator>,
    call_contract: CallContract,
    result_kind: FunctionResultKind,
    sheet_span_policy: SheetSpanPolicy,
    volatility: Volatility,
    dependency_kind: DependencyKind,
    dependency_minimum_version: CompatibilityVersion,
    storage_prefix_policy: StoragePrefixPolicy,
    minimum_version: CompatibilityVersion,
    array_result_minimum_version: CompatibilityVersion,
    catalog_array_result: bool,
    public_catalog: bool,
    official: bool,
    builtin_callable: Option<BuiltinCallable>,
    aggregate_callable: Option<AggregateCallableCapability>,
    is_analysis_toolpak: bool,
}

impl FunctionDescriptor {
    const fn new(canonical_name: &'static str, evaluator: Evaluator) -> Self {
        Self {
            id: FunctionId::new(canonical_name),
            canonical_name,
            aliases: &[],
            evaluator,
            array_evaluator: None,
            call_contract: evaluator.call_contract(),
            result_kind: FunctionResultKind::Scalar,
            sheet_span_policy: SheetSpanPolicy::Unsupported,
            volatility: Volatility::None,
            dependency_kind: DependencyKind::Standard,
            dependency_minimum_version: CompatibilityVersion::Baseline,
            storage_prefix_policy: StoragePrefixPolicy::ExcelNamespaces,
            minimum_version: CompatibilityVersion::Baseline,
            array_result_minimum_version: CompatibilityVersion::Baseline,
            catalog_array_result: false,
            public_catalog: true,
            official: true,
            builtin_callable: None,
            aggregate_callable: None,
            is_analysis_toolpak: false,
        }
    }

    const fn with_aliases(mut self, aliases: &'static [FunctionAlias]) -> Self {
        self.aliases = aliases;
        self
    }

    const fn with_array_evaluator(mut self, evaluator: ArrayEvaluator) -> Self {
        self.array_evaluator = Some(evaluator);
        self.result_kind = FunctionResultKind::Array;
        self.catalog_array_result = true;
        self
    }

    /// Evaluates a function that returns one value with `evaluator` in an array context, as
    /// `TYPE` does to answer 64 for an array.
    const fn with_scalar_array_evaluator(mut self, evaluator: ArrayEvaluator) -> Self {
        self.array_evaluator = Some(evaluator);
        self
    }

    /// Evaluates a function with `evaluator` in an array context from `minimum_version` on, where
    /// it reads one value outside one.
    const fn with_scalar_array_evaluator_from(
        mut self,
        evaluator: ArrayEvaluator,
        minimum_version: CompatibilityVersion,
    ) -> Self {
        self.array_evaluator = Some(evaluator);
        self.array_result_minimum_version = minimum_version;
        self
    }

    const fn with_array_evaluator_from(
        mut self,
        evaluator: ArrayEvaluator,
        minimum_version: CompatibilityVersion,
    ) -> Self {
        self.array_evaluator = Some(evaluator);
        self.result_kind = FunctionResultKind::Array;
        self.array_result_minimum_version = minimum_version;
        self.catalog_array_result = true;
        self
    }

    const fn with_contextual_result(mut self, evaluator: Option<ArrayEvaluator>) -> Self {
        self.array_evaluator = evaluator;
        self.result_kind = FunctionResultKind::Contextual;
        self.catalog_array_result = true;
        self
    }

    const fn with_callable_result(mut self) -> Self {
        self.result_kind = FunctionResultKind::Callable;
        self.catalog_array_result = true;
        self
    }

    const fn with_catalog_array_result(mut self) -> Self {
        self.catalog_array_result = true;
        self
    }

    const fn with_reference_result(mut self) -> Self {
        self.result_kind = FunctionResultKind::Reference;
        self
    }

    const fn with_reference_array_result(mut self, evaluator: ArrayEvaluator) -> Self {
        self.array_evaluator = Some(evaluator);
        self.result_kind = FunctionResultKind::ReferenceOrArray;
        self.catalog_array_result = true;
        self
    }

    /// Marks a function from Excel's Analysis ToolPak, which returns `#VALUE!` for a range of
    /// several cells in a value argument rather than intersecting or lifting it (Mac Excel 16.114
    /// `EOMONTH(A1:A3,0)` in any formula), while it lifts a computed array, and `#VALUE!` for a
    /// logical value (see `EvalContext::reading_toolpak_arguments`).
    const fn in_analysis_toolpak(mut self) -> Self {
        self.is_analysis_toolpak = true;
        self
    }

    const fn with_sheet_span_policy(mut self, policy: SheetSpanPolicy) -> Self {
        self.sheet_span_policy = policy;
        self
    }

    const fn with_volatility(mut self, volatility: Volatility) -> Self {
        self.volatility = volatility;
        self
    }

    const fn with_dependency_kind(mut self, kind: DependencyKind) -> Self {
        self.dependency_kind = kind;
        self
    }

    /// Gives the descriptor `kind` from `minimum_version`; earlier versions keep the standard kind.
    const fn with_dependency_kind_from(
        mut self,
        kind: DependencyKind,
        minimum_version: CompatibilityVersion,
    ) -> Self {
        self.dependency_kind = kind;
        self.dependency_minimum_version = minimum_version;
        self
    }

    const fn with_minimum_version(mut self, version: CompatibilityVersion) -> Self {
        self.minimum_version = version;
        self
    }

    const fn unofficial(mut self) -> Self {
        self.official = false;
        self
    }

    const fn with_builtin_aggregate(mut self, capability: AggregateCallableCapability) -> Self {
        self.builtin_callable = Some(BuiltinCallable(self.id));
        self.aggregate_callable = Some(capability);
        self
    }

    pub(super) const fn id(self) -> FunctionId {
        self.id
    }

    pub(super) const fn canonical_name(self) -> &'static str {
        self.canonical_name
    }

    pub(super) const fn aliases(self) -> &'static [FunctionAlias] {
        self.aliases
    }

    pub(super) const fn evaluator(self) -> Evaluator {
        self.evaluator
    }

    pub(super) const fn array_evaluator(self) -> Option<ArrayEvaluator> {
        self.array_evaluator
    }

    #[cfg(test)]
    pub(super) fn array_evaluator_for_version(
        self,
        version: CompatibilityVersion,
    ) -> Option<ArrayEvaluator> {
        (self.array_result_minimum_version <= version)
            .then_some(self.array_evaluator)
            .flatten()
    }

    pub(super) const fn call_contract(self) -> CallContract {
        self.call_contract
    }

    pub(super) const fn result_kind(self) -> FunctionResultKind {
        self.result_kind
    }

    #[cfg(test)]
    pub(super) fn result_kind_for_version(
        self,
        version: CompatibilityVersion,
    ) -> FunctionResultKind {
        if self.array_evaluator_for_version(version).is_none()
            && self.array_result_minimum_version > CompatibilityVersion::Baseline
        {
            FunctionResultKind::Scalar
        } else {
            self.result_kind
        }
    }

    pub(super) const fn is_analysis_toolpak(self) -> bool {
        self.is_analysis_toolpak
    }

    pub(super) const fn sheet_span_policy(self) -> SheetSpanPolicy {
        self.sheet_span_policy
    }

    pub(super) const fn volatility(self) -> Volatility {
        self.volatility
    }

    pub(super) const fn dependency_kind(self) -> DependencyKind {
        self.dependency_kind
    }

    #[cfg(test)]
    pub(super) fn dependency_kind_for_version(
        self,
        version: CompatibilityVersion,
    ) -> DependencyKind {
        if self.dependency_minimum_version <= version {
            self.dependency_kind
        } else {
            DependencyKind::Standard
        }
    }

    pub(super) const fn storage_prefix_policy(self) -> StoragePrefixPolicy {
        self.storage_prefix_policy
    }

    pub(super) const fn minimum_version(self) -> CompatibilityVersion {
        self.minimum_version
    }

    #[cfg(test)]
    pub(super) const fn catalog_returns_array(self) -> bool {
        self.catalog_array_result
    }

    pub(super) fn catalog_returns_array_for_version(self, version: CompatibilityVersion) -> bool {
        self.catalog_array_result && self.array_result_minimum_version <= version
    }

    pub(super) const fn is_in_public_catalog(self) -> bool {
        self.public_catalog
    }

    pub(super) const fn is_official(self) -> bool {
        self.official
    }

    pub(super) const fn builtin_callable(self) -> Option<BuiltinCallable> {
        self.builtin_callable
    }

    pub(super) const fn aggregate_callable(self) -> Option<AggregateCallableCapability> {
        self.aggregate_callable
    }
}

macro_rules! function {
    ($variant:ident, $name:literal, Legacy) => {
        FunctionDescriptor::new($name, Evaluator::Legacy(LegacyFunction::$variant))
    };
    ($variant:ident, $name:literal, Logical) => {
        FunctionDescriptor::new($name, Evaluator::Logical(LogicalFunction::$variant))
    };
    ($variant:ident, $name:literal, Aggregate) => {
        FunctionDescriptor::new($name, Evaluator::Aggregate(AggregateFunction::$variant))
    };
    ($variant:ident, $name:literal, Grouped) => {
        FunctionDescriptor::new($name, Evaluator::Grouped(GroupedFunction::$variant))
    };
    ($variant:ident, $name:literal, Database) => {
        FunctionDescriptor::new($name, Evaluator::Database(DatabaseFunction::$variant))
    };
    ($variant:ident, $name:literal, Math) => {
        FunctionDescriptor::new($name, Evaluator::Math(MathFunction::$variant))
    };
    ($variant:ident, $name:literal, Roman) => {
        FunctionDescriptor::new($name, Evaluator::Roman(RomanFunction::$variant))
    };
    ($variant:ident, $name:literal, Trigonometry) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::Trigonometry(TrigonometryFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, Combinatorics) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::Combinatorics(CombinatoricsFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, SumOfSquares) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::SumOfSquares(SumOfSquaresFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, Engineering) => {
        FunctionDescriptor::new($name, Evaluator::Engineering(EngineeringFunction::$variant))
    };
    ($variant:ident, $name:literal, Lookup) => {
        FunctionDescriptor::new($name, Evaluator::Lookup(LookupFunction::$variant))
    };
    ($variant:ident, $name:literal, Information) => {
        FunctionDescriptor::new($name, Evaluator::Information(InformationFunction::$variant))
    };
    ($variant:ident, $name:literal, Text) => {
        FunctionDescriptor::new($name, Evaluator::Text(TextFunction::$variant))
    };
    ($variant:ident, $name:literal, TextAdditional) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::TextAdditional(TextAdditionalFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, ModernText) => {
        FunctionDescriptor::new($name, Evaluator::ModernText(ModernTextFunction::$variant))
    };
    ($variant:ident, $name:literal, Date) => {
        FunctionDescriptor::new($name, Evaluator::Date(DateFunction::$variant))
    };
    ($variant:ident, $name:literal, DateAdditional) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::DateAdditional(DateAdditionalFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, Dynamic) => {
        FunctionDescriptor::new($name, Evaluator::Dynamic(DynamicFunction::$variant))
    };
    ($variant:ident, $name:literal, Array) => {
        FunctionDescriptor::new($name, Evaluator::Array(ArrayFunction::$variant))
    };
    ($variant:ident, $name:literal, Regression) => {
        FunctionDescriptor::new($name, Evaluator::Regression(RegressionFunction::$variant))
    };
    ($variant:ident, $name:literal, Statistical) => {
        FunctionDescriptor::new($name, Evaluator::Statistical(StatisticalFunction::$variant))
    };
    ($variant:ident, $name:literal, StatisticalAdditional) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::StatisticalAdditional(StatisticalAdditionalFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, Distribution) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::Distribution(DistributionFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, Financial) => {
        FunctionDescriptor::new($name, Evaluator::Financial(FinancialFunction::$variant))
    };
    ($variant:ident, $name:literal, FinancialAdditional) => {
        FunctionDescriptor::new(
            $name,
            Evaluator::FinancialAdditional(FinancialAdditionalFunction::$variant),
        )
    };
    ($variant:ident, $name:literal, FixedIncome) => {
        FunctionDescriptor::new($name, Evaluator::FixedIncome(FixedIncomeFunction::$variant))
    };
    (Areas, "AREAS", Areas) => {
        FunctionDescriptor::new("AREAS", Evaluator::Areas)
    };
}

const COLLECT_ACROSS_SHEETS: SheetSpanPolicy = SheetSpanPolicy::CollectAcrossSheets;
const VALUE_ON_SHEET_SPAN: SheetSpanPolicy = SheetSpanPolicy::ReturnExcelError(ErrorKind::Value);
const REF_ON_SHEET_SPAN: SheetSpanPolicy = SheetSpanPolicy::ReturnExcelError(ErrorKind::Ref);
const GEOMETRY_DEPENDENCY: DependencyKind =
    DependencyKind::ReferenceMetadataOnly(ReferenceMetadataKind::Geometry);

// This is the sole inventory of supported functions and accepted public aliases. Keep behavior
// flags beside each canonical registration so evaluation, capability analysis and catalog
// serialization cannot drift into independent name lists.
const DESCRIPTORS: &[FunctionDescriptor] = &[
    function!(If, "IF", Legacy)
        .with_array_evaluator(ArrayEvaluator::Legacy(LegacyArrayFunction::If)),
    function!(And, "AND", Legacy).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(IfError, "IFERROR", Legacy)
        .with_array_evaluator(ArrayEvaluator::Legacy(LegacyArrayFunction::IfError)),
    function!(Lower, "LOWER", Legacy),
    function!(Text, "TEXT", Legacy),
    function!(CountIf, "COUNTIF", Legacy),
    function!(CountIfs, "COUNTIFS", Legacy),
    function!(SumProduct, "SUMPRODUCT", Legacy),
    function!(Index, "INDEX", Legacy)
        .with_reference_array_result(ArrayEvaluator::Legacy(LegacyArrayFunction::Index))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN),
    function!(Match, "MATCH", Legacy),
    function!(DummyFunction, "__XLUDF.DUMMYFUNCTION", Legacy).unofficial(),
    function!(True, "TRUE", Logical),
    function!(False, "FALSE", Logical),
    function!(Not, "NOT", Logical),
    function!(Or, "OR", Logical).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Xor, "XOR", Logical).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(IfNa, "IFNA", Logical)
        .with_array_evaluator(ArrayEvaluator::Legacy(LegacyArrayFunction::IfNa)),
    function!(Ifs, "IFS", Logical)
        .with_array_evaluator(ArrayEvaluator::Selection(SelectionFunction::Ifs)),
    function!(Switch, "SWITCH", Logical)
        .with_array_evaluator(ArrayEvaluator::Selection(SelectionFunction::Switch)),
    function!(Sum, "SUM", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(Average, "AVERAGE", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(Min, "MIN", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(Max, "MAX", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(Count, "COUNT", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(CountA, "COUNTA", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(CountBlank, "COUNTBLANK", Aggregate),
    function!(Product, "PRODUCT", Aggregate)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_builtin_aggregate(AggregateCallableCapability::Unary),
    function!(Subtotal, "SUBTOTAL", Aggregate),
    function!(Aggregate, "AGGREGATE", Aggregate)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(SumIf, "SUMIF", Aggregate)
        .with_dependency_kind(DependencyKind::ResizedCriteriaValueRange),
    function!(SumIfs, "SUMIFS", Aggregate),
    function!(AverageIf, "AVERAGEIF", Aggregate)
        .with_dependency_kind(DependencyKind::ResizedCriteriaValueRange),
    function!(AverageIfs, "AVERAGEIFS", Aggregate),
    function!(Average, "DAVERAGE", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Count, "DCOUNT", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(CountA, "DCOUNTA", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Get, "DGET", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Max, "DMAX", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Min, "DMIN", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Product, "DPRODUCT", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(StDev, "DSTDEV", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(StDevP, "DSTDEVP", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Sum, "DSUM", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Var, "DVAR", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(VarP, "DVARP", Database).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Abs, "ABS", Math),
    function!(Base, "BASE", Math),
    function!(Ceiling, "CEILING", Math),
    function!(CeilingMath, "CEILING.MATH", Math),
    function!(CeilingPrecise, "CEILING.PRECISE", Math),
    function!(Decimal, "DECIMAL", Math),
    function!(Even, "EVEN", Math),
    function!(Exp, "EXP", Math),
    function!(Floor, "FLOOR", Math),
    function!(FloorMath, "FLOOR.MATH", Math),
    function!(FloorPrecise, "FLOOR.PRECISE", Math),
    function!(Int, "INT", Math),
    function!(IsoCeiling, "ISO.CEILING", Math),
    function!(Ln, "LN", Math),
    function!(Log, "LOG", Math),
    function!(Log10, "LOG10", Math),
    function!(Mod, "MOD", Math),
    function!(MRound, "MROUND", Math).in_analysis_toolpak(),
    function!(Odd, "ODD", Math),
    function!(Pi, "PI", Math),
    function!(Power, "POWER", Math),
    function!(Quotient, "QUOTIENT", Math).in_analysis_toolpak(),
    function!(Rand, "RAND", Math)
        .with_volatility(Volatility::Random)
        .with_minimum_version(CompatibilityVersion::V0_1_26),
    function!(RandBetween, "RANDBETWEEN", Math)
        .in_analysis_toolpak()
        .with_volatility(Volatility::Random)
        .with_minimum_version(CompatibilityVersion::V0_1_26),
    function!(Round, "ROUND", Math),
    function!(RoundDown, "ROUNDDOWN", Math),
    function!(RoundUp, "ROUNDUP", Math),
    function!(SeriesSum, "SERIESSUM", Math).in_analysis_toolpak(),
    function!(Sign, "SIGN", Math),
    function!(Sqrt, "SQRT", Math),
    function!(SqrtPi, "SQRTPI", Math).in_analysis_toolpak(),
    function!(Trunc, "TRUNC", Math),
    function!(Arabic, "ARABIC", Roman).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Roman, "ROMAN", Roman).with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Acos, "ACOS", Trigonometry),
    function!(Acosh, "ACOSH", Trigonometry),
    function!(Acot, "ACOT", Trigonometry),
    function!(Acoth, "ACOTH", Trigonometry),
    function!(Asin, "ASIN", Trigonometry),
    function!(Asinh, "ASINH", Trigonometry),
    function!(Atan, "ATAN", Trigonometry),
    function!(Atan2, "ATAN2", Trigonometry),
    function!(Atanh, "ATANH", Trigonometry),
    function!(Cos, "COS", Trigonometry),
    function!(Cosh, "COSH", Trigonometry),
    function!(Cot, "COT", Trigonometry),
    function!(Coth, "COTH", Trigonometry),
    function!(Csc, "CSC", Trigonometry),
    function!(Csch, "CSCH", Trigonometry),
    function!(Degrees, "DEGREES", Trigonometry),
    function!(Radians, "RADIANS", Trigonometry),
    function!(Sec, "SEC", Trigonometry),
    function!(Sech, "SECH", Trigonometry),
    function!(Sin, "SIN", Trigonometry),
    function!(Sinh, "SINH", Trigonometry),
    function!(Tan, "TAN", Trigonometry),
    function!(Tanh, "TANH", Trigonometry),
    function!(Combin, "COMBIN", Combinatorics),
    function!(Combina, "COMBINA", Combinatorics),
    function!(Fact, "FACT", Combinatorics),
    function!(FactDouble, "FACTDOUBLE", Combinatorics).in_analysis_toolpak(),
    function!(Gcd, "GCD", Combinatorics).in_analysis_toolpak(),
    function!(Lcm, "LCM", Combinatorics).in_analysis_toolpak(),
    function!(Multinomial, "MULTINOMIAL", Combinatorics).in_analysis_toolpak(),
    function!(Permut, "PERMUT", Combinatorics),
    function!(PermutationA, "PERMUTATIONA", Combinatorics),
    function!(SumSq, "SUMSQ", SumOfSquares).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(SumX2My2, "SUMX2MY2", SumOfSquares),
    function!(SumX2Py2, "SUMX2PY2", SumOfSquares),
    function!(SumXMy2, "SUMXMY2", SumOfSquares),
    function!(BesselI, "BESSELI", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(BesselJ, "BESSELJ", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(BesselK, "BESSELK", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(BesselY, "BESSELY", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(Bin2Dec, "BIN2DEC", Engineering).in_analysis_toolpak(),
    function!(Bin2Hex, "BIN2HEX", Engineering).in_analysis_toolpak(),
    function!(Bin2Oct, "BIN2OCT", Engineering).in_analysis_toolpak(),
    function!(BitAnd, "BITAND", Engineering),
    function!(BitLShift, "BITLSHIFT", Engineering),
    function!(BitOr, "BITOR", Engineering),
    function!(BitRShift, "BITRSHIFT", Engineering),
    function!(BitXor, "BITXOR", Engineering),
    function!(Dec2Bin, "DEC2BIN", Engineering).in_analysis_toolpak(),
    function!(Dec2Hex, "DEC2HEX", Engineering).in_analysis_toolpak(),
    function!(Dec2Oct, "DEC2OCT", Engineering).in_analysis_toolpak(),
    function!(Delta, "DELTA", Engineering).in_analysis_toolpak(),
    function!(Erf, "ERF", Engineering).in_analysis_toolpak(),
    function!(ErfPrecise, "ERF.PRECISE", Engineering).in_analysis_toolpak(),
    function!(Erfc, "ERFC", Engineering).in_analysis_toolpak(),
    function!(ErfcPrecise, "ERFC.PRECISE", Engineering).in_analysis_toolpak(),
    function!(GeStep, "GESTEP", Engineering).in_analysis_toolpak(),
    function!(Hex2Bin, "HEX2BIN", Engineering).in_analysis_toolpak(),
    function!(Hex2Dec, "HEX2DEC", Engineering).in_analysis_toolpak(),
    function!(Hex2Oct, "HEX2OCT", Engineering).in_analysis_toolpak(),
    function!(Oct2Bin, "OCT2BIN", Engineering).in_analysis_toolpak(),
    function!(Oct2Dec, "OCT2DEC", Engineering).in_analysis_toolpak(),
    function!(Oct2Hex, "OCT2HEX", Engineering).in_analysis_toolpak(),
    function!(Convert, "CONVERT", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(Complex, "COMPLEX", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImAbs, "IMABS", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImArgument, "IMARGUMENT", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImConjugate, "IMCONJUGATE", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImDiv, "IMDIV", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImExp, "IMEXP", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImImaginary, "IMAGINARY", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImLn, "IMLN", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImLog10, "IMLOG10", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(ImLog2, "IMLOG2", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(ImPower, "IMPOWER", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImProduct, "IMPRODUCT", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImReal, "IMREAL", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImSqrt, "IMSQRT", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImSub, "IMSUB", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImSum, "IMSUM", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_14),
    function!(ImCos, "IMCOS", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImCosh, "IMCOSH", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImCot, "IMCOT", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImCsc, "IMCSC", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImCsch, "IMCSCH", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImSec, "IMSEC", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImSech, "IMSECH", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImSin, "IMSIN", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImSinh, "IMSINH", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ImTan, "IMTAN", Engineering)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Address, "ADDRESS", Lookup),
    function!(Choose, "CHOOSE", Lookup)
        .with_array_evaluator(ArrayEvaluator::Selection(SelectionFunction::Choose)),
    function!(Column, "COLUMN", Lookup)
        .with_scalar_array_evaluator_from(
            ArrayEvaluator::Legacy(LegacyArrayFunction::Column),
            CompatibilityVersion::V0_2_2,
        )
        .with_dependency_kind_from(GEOMETRY_DEPENDENCY, CompatibilityVersion::V0_2_2),
    function!(Columns, "COLUMNS", Lookup)
        .with_dependency_kind_from(GEOMETRY_DEPENDENCY, CompatibilityVersion::V0_2_2),
    function!(HLookup, "HLOOKUP", Lookup),
    function!(Hyperlink, "HYPERLINK", Lookup),
    function!(Indirect, "INDIRECT", Lookup)
        .with_reference_result()
        .with_dependency_kind(DependencyKind::DynamicReference(
            DynamicReferenceKind::Indirect,
        )),
    function!(Lookup, "LOOKUP", Lookup),
    function!(Offset, "OFFSET", Lookup)
        .with_reference_result()
        .with_sheet_span_policy(REF_ON_SHEET_SPAN)
        .with_dependency_kind(DependencyKind::DynamicReference(
            DynamicReferenceKind::Offset,
        )),
    function!(Rows, "ROWS", Lookup)
        .with_dependency_kind_from(GEOMETRY_DEPENDENCY, CompatibilityVersion::V0_2_2),
    function!(Row, "ROW", Lookup)
        .with_scalar_array_evaluator_from(
            ArrayEvaluator::Legacy(LegacyArrayFunction::Row),
            CompatibilityVersion::V0_2_2,
        )
        .with_dependency_kind_from(GEOMETRY_DEPENDENCY, CompatibilityVersion::V0_2_2),
    function!(Sheet, "SHEET", Lookup)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::SheetIndex,
        ))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Sheets, "SHEETS", Lookup)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::SheetCount,
        ))
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(VLookup, "VLOOKUP", Lookup).with_sheet_span_policy(VALUE_ON_SHEET_SPAN),
    function!(XMatch, "XMATCH", Lookup).with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(XLookup, "XLOOKUP", Lookup)
        .with_array_evaluator_from(ArrayEvaluator::XLookup, CompatibilityVersion::V0_1_16),
    function!(GroupBy, "GROUPBY", Grouped)
        .with_array_evaluator(ArrayEvaluator::Grouped(GroupedArrayFunction::GroupBy))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(PercentOf, "PERCENTOF", Grouped)
        .with_builtin_aggregate(AggregateCallableCapability::Relative)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(PivotBy, "PIVOTBY", Grouped)
        .with_array_evaluator(ArrayEvaluator::Grouped(GroupedArrayFunction::PivotBy))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Cell, "CELL", Information).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ErrorType, "ERROR.TYPE", Information),
    function!(FormulaText, "FORMULATEXT", Information)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::FormulaText,
        ))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(IsBlank, "ISBLANK", Information),
    function!(IsErr, "ISERR", Information),
    function!(IsError, "ISERROR", Information),
    function!(IsEven, "ISEVEN", Information).in_analysis_toolpak(),
    function!(IsFormula, "ISFORMULA", Information)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::FormulaPredicate,
        ))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(IsLogical, "ISLOGICAL", Information),
    function!(IsNa, "ISNA", Information),
    function!(IsNonText, "ISNONTEXT", Information),
    function!(IsNumber, "ISNUMBER", Information),
    function!(IsOdd, "ISODD", Information).in_analysis_toolpak(),
    function!(IsRef, "ISREF", Information)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::Predicate,
        ))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN),
    function!(IsText, "ISTEXT", Information),
    function!(N, "N", Information),
    function!(Na, "NA", Information),
    function!(T, "T", Information),
    function!(Type, "TYPE", Information).with_scalar_array_evaluator(ArrayEvaluator::Type),
    function!(Concat, "CONCAT", Text).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Exact, "EXACT", Text),
    function!(Find, "FIND", Text),
    function!(Left, "LEFT", Text),
    function!(Len, "LEN", Text),
    function!(Mid, "MID", Text),
    function!(Proper, "PROPER", Text),
    function!(Replace, "REPLACE", Text),
    function!(Rept, "REPT", Text),
    function!(Right, "RIGHT", Text),
    function!(Search, "SEARCH", Text),
    function!(Substitute, "SUBSTITUTE", Text),
    function!(TextJoin, "TEXTJOIN", Text).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Trim, "TRIM", Text),
    function!(Upper, "UPPER", Text),
    function!(BahtText, "BAHTTEXT", TextAdditional)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Asc, "ASC", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Dbcs, "DBCS", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(FindB, "FINDB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(LeftB, "LEFTB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(LenB, "LENB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(MidB, "MIDB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ReplaceB, "REPLACEB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(RightB, "RIGHTB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(SearchB, "SEARCHB", Text).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Char, "CHAR", TextAdditional),
    function!(Code, "CODE", TextAdditional).with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(NumberValue, "NUMBERVALUE", TextAdditional)
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(Clean, "CLEAN", TextAdditional),
    function!(Concatenate, "CONCATENATE", TextAdditional),
    function!(Dollar, "DOLLAR", TextAdditional),
    function!(EncodeUrl, "ENCODEURL", TextAdditional)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Fixed, "FIXED", TextAdditional).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(TextAfter, "TEXTAFTER", TextAdditional),
    function!(TextBefore, "TEXTBEFORE", TextAdditional),
    function!(UniChar, "UNICHAR", TextAdditional),
    function!(Unicode, "UNICODE", TextAdditional),
    function!(Value, "VALUE", TextAdditional),
    function!(ValueToText, "VALUETOTEXT", TextAdditional),
    function!(ArrayToText, "ARRAYTOTEXT", ModernText)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(RegexExtract, "REGEXEXTRACT", ModernText)
        .with_array_evaluator(ArrayEvaluator::ModernText(
            ModernTextArrayFunction::RegexExtract,
        ))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(FilterXml, "FILTERXML", ModernText)
        .with_array_evaluator(ArrayEvaluator::ModernText(
            ModernTextArrayFunction::FilterXml,
        ))
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(RegexReplace, "REGEXREPLACE", ModernText)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(RegexTest, "REGEXTEST", ModernText)
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(TextSplit, "TEXTSPLIT", ModernText)
        .with_array_evaluator(ArrayEvaluator::ModernText(
            ModernTextArrayFunction::TextSplit,
        ))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Date, "DATE", Date),
    function!(DateValue, "DATEVALUE", Date).with_minimum_version(CompatibilityVersion::V0_1_16),
    function!(DateDif, "DATEDIF", Date),
    function!(Day, "DAY", Date),
    function!(EDate, "EDATE", Date).in_analysis_toolpak(),
    function!(Eomonth, "EOMONTH", Date).in_analysis_toolpak(),
    function!(Month, "MONTH", Date),
    function!(NetworkDays, "NETWORKDAYS", Date).in_analysis_toolpak(),
    function!(NetworkDaysIntl, "NETWORKDAYS.INTL", Date)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_16),
    function!(Now, "NOW", Date).with_volatility(Volatility::Now),
    function!(Today, "TODAY", Date).with_volatility(Volatility::Today),
    function!(TimeValue, "TIMEVALUE", Date).with_minimum_version(CompatibilityVersion::V0_1_16),
    function!(Weekday, "WEEKDAY", Date),
    function!(Workday, "WORKDAY", Date).in_analysis_toolpak(),
    function!(WorkdayIntl, "WORKDAY.INTL", Date)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_16),
    function!(Year, "YEAR", Date),
    function!(YearFrac, "YEARFRAC", Date).in_analysis_toolpak(),
    function!(Days, "DAYS", DateAdditional),
    function!(Days360, "DAYS360", DateAdditional),
    function!(Hour, "HOUR", DateAdditional),
    function!(IsoWeekNum, "ISOWEEKNUM", DateAdditional),
    function!(Minute, "MINUTE", DateAdditional),
    function!(Second, "SECOND", DateAdditional),
    function!(Time, "TIME", DateAdditional),
    function!(WeekNum, "WEEKNUM", DateAdditional).in_analysis_toolpak(),
    function!(ByCol, "BYCOL", Dynamic)
        .with_array_evaluator(ArrayEvaluator::Dynamic(DynamicArrayFunction::ByCol)),
    function!(ByRow, "BYROW", Dynamic)
        .with_array_evaluator(ArrayEvaluator::Dynamic(DynamicArrayFunction::ByRow)),
    function!(IsOmitted, "ISOMITTED", Dynamic).with_catalog_array_result(),
    function!(Lambda, "LAMBDA", Dynamic).with_callable_result(),
    function!(Let, "LET", Dynamic).with_contextual_result(None),
    function!(MakeArray, "MAKEARRAY", Dynamic)
        .with_array_evaluator(ArrayEvaluator::Dynamic(DynamicArrayFunction::MakeArray)),
    function!(Map, "MAP", Dynamic).with_array_evaluator(ArrayEvaluator::Map),
    function!(Reduce, "REDUCE", Dynamic)
        .with_contextual_result(Some(ArrayEvaluator::Dynamic(DynamicArrayFunction::Reduce))),
    function!(Scan, "SCAN", Dynamic)
        .with_array_evaluator(ArrayEvaluator::Dynamic(DynamicArrayFunction::Scan)),
    function!(ChooseCols, "CHOOSECOLS", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::ChooseCols)),
    function!(ChooseRows, "CHOOSEROWS", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::ChooseRows)),
    function!(Drop, "DROP", Array).with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Drop)),
    function!(Expand, "EXPAND", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Expand))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Filter, "FILTER", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Filter)),
    function!(Frequency, "FREQUENCY", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Frequency))
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(HStack, "HSTACK", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::HStack)),
    function!(MInverse, "MINVERSE", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::MInverse))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(MDeterm, "MDETERM", Math).with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(MMult, "MMULT", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::MMult)),
    function!(ModeMult, "MODE.MULT", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::ModeMult))
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(MUnit, "MUNIT", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::MUnit))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(RandArray, "RANDARRAY", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::RandArray))
        .with_volatility(Volatility::Random)
        .with_minimum_version(CompatibilityVersion::V0_1_26),
    function!(Sequence, "SEQUENCE", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Sequence)),
    function!(Sort, "SORT", Array).with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Sort)),
    function!(SortBy, "SORTBY", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::SortBy))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Take, "TAKE", Array).with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Take)),
    function!(ToCol, "TOCOL", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::ToCol))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(ToRow, "TOROW", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::ToRow))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Transpose, "TRANSPOSE", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Transpose)),
    function!(TrimRange, "TRIMRANGE", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::TrimRange))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Unique, "UNIQUE", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::Unique)),
    function!(VStack, "VSTACK", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::VStack)),
    function!(WrapCols, "WRAPCOLS", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::WrapCols))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(WrapRows, "WRAPROWS", Array)
        .with_array_evaluator(ArrayEvaluator::Array(ArrayFunction::WrapRows))
        .with_minimum_version(CompatibilityVersion::V0_1_10),
    function!(Growth, "GROWTH", Regression)
        .with_array_evaluator(ArrayEvaluator::Regression(RegressionFunction::Growth))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(LinEst, "LINEST", Regression)
        .with_array_evaluator(ArrayEvaluator::Regression(RegressionFunction::LinEst))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(LogEst, "LOGEST", Regression)
        .with_array_evaluator(ArrayEvaluator::Regression(RegressionFunction::LogEst))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(Trend, "TREND", Regression)
        .with_array_evaluator(ArrayEvaluator::Regression(RegressionFunction::Trend))
        .with_minimum_version(CompatibilityVersion::V0_1_11),
    function!(ChiSqTest, "CHISQ.TEST", Statistical)
        .with_aliases(&[FunctionAlias::official("CHITEST")])
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Correl, "CORREL", Statistical),
    function!(CovarianceP, "COVARIANCE.P", Statistical)
        .with_aliases(&[FunctionAlias::official("COVAR")]),
    function!(CovarianceS, "COVARIANCE.S", Statistical)
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(FTest, "F.TEST", Statistical)
        .with_aliases(&[FunctionAlias::official("FTEST")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TTest, "T.TEST", Statistical)
        .with_aliases(&[FunctionAlias::official("TTEST")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(ZTest, "Z.TEST", Statistical)
        .with_aliases(&[FunctionAlias::official("ZTEST")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(Intercept, "INTERCEPT", Statistical),
    function!(Large, "LARGE", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::Large,
        )),
    function!(MaxIfs, "MAXIFS", Statistical),
    function!(Median, "MEDIAN", Statistical).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(MinIfs, "MINIFS", Statistical),
    function!(ModeSingle, "MODE.SNGL", Statistical)
        .with_aliases(&[FunctionAlias::official("MODE")]),
    function!(NormSDistLegacy, "NORMSDIST", Statistical),
    function!(NormSDist, "NORM.S.DIST", Statistical),
    function!(Pearson, "PEARSON", Statistical),
    function!(PercentileInc, "PERCENTILE.INC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::PercentileInc,
        ))
        .with_aliases(&[FunctionAlias::official("PERCENTILE")]),
    function!(PercentileExc, "PERCENTILE.EXC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::PercentileExc,
        ))
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(PercentRankInc, "PERCENTRANK.INC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_aliases(&[FunctionAlias::official("PERCENTRANK")]),
    function!(PercentRankExc, "PERCENTRANK.EXC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(Prob, "PROB", Statistical).with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(QuartileInc, "QUARTILE.INC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::QuartileInc,
        ))
        .with_aliases(&[FunctionAlias::official("QUARTILE")]),
    function!(QuartileExc, "QUARTILE.EXC", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::QuartileExc,
        ))
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(RankEq, "RANK.EQ", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_aliases(&[FunctionAlias::official("RANK")]),
    function!(RankAvg, "RANK.AVG", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(ForecastLinear, "FORECAST.LINEAR", Statistical)
        .with_aliases(&[FunctionAlias::official("FORECAST")])
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(Rsq, "RSQ", Statistical),
    function!(Slope, "SLOPE", Statistical),
    function!(Small, "SMALL", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_scalar_array_evaluator(ArrayEvaluator::OrderStatistic(
            OrderStatisticFunction::Small,
        )),
    function!(StDevS, "STDEV.S", Statistical)
        .with_aliases(&[FunctionAlias::official("STDEV")])
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Steyx, "STEYX", Statistical).with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(TrimMean, "TRIMMEAN", Statistical)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(VarS, "VAR.S", Statistical)
        .with_aliases(&[FunctionAlias::official("VAR")])
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(AveDev, "AVEDEV", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(AverageA, "AVERAGEA", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(DevSq, "DEVSQ", StatisticalAdditional).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(ExponDist, "EXPON.DIST", StatisticalAdditional)
        .with_aliases(&[FunctionAlias::official("EXPONDIST")]),
    function!(Fisher, "FISHER", StatisticalAdditional)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(FisherInv, "FISHERINV", StatisticalAdditional)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(Gauss, "GAUSS", StatisticalAdditional),
    function!(GeoMean, "GEOMEAN", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(HarMean, "HARMEAN", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Kurt, "KURT", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(MaxA, "MAXA", StatisticalAdditional).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(MinA, "MINA", StatisticalAdditional).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(NormDist, "NORM.DIST", StatisticalAdditional)
        .with_aliases(&[FunctionAlias::official("NORMDIST")]),
    function!(Phi, "PHI", StatisticalAdditional),
    function!(PoissonDist, "POISSON.DIST", StatisticalAdditional)
        .with_aliases(&[FunctionAlias::official("POISSON")]),
    function!(Skew, "SKEW", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(SkewP, "SKEW.P", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Standardize, "STANDARDIZE", StatisticalAdditional),
    function!(StDevP, "STDEV.P", StatisticalAdditional)
        .with_aliases(&[FunctionAlias::official("STDEVP")])
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(VarP, "VAR.P", StatisticalAdditional)
        .with_aliases(&[FunctionAlias::official("VARP")])
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(StDevA, "STDEVA", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(StDevPA, "STDEVPA", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(VarA, "VARA", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(VarPA, "VARPA", StatisticalAdditional)
        .with_sheet_span_policy(COLLECT_ACROSS_SHEETS)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(BetaDist, "BETA.DIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(NormInv, "NORM.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("NORMINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(NormSInv, "NORM.S.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("NORMSINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(LogNormDist, "LOGNORM.DIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    // LOGNORMDIST omits the cumulative flag and always evaluates the CDF.
    function!(LogNormDistLegacy, "LOGNORMDIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(LogNormInv, "LOGNORM.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("LOGINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(FDist, "F.DIST", Distribution).with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(FDistRt, "F.DIST.RT", Distribution)
        .with_aliases(&[FunctionAlias::official("FDIST")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(FInv, "F.INV", Distribution).with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(FInvRt, "F.INV.RT", Distribution)
        .with_aliases(&[FunctionAlias::official("FINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TDist, "T.DIST", Distribution).with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TDistRt, "T.DIST.RT", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TDist2T, "T.DIST.2T", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TInv, "T.INV", Distribution).with_minimum_version(CompatibilityVersion::V0_1_13),
    function!(TInv2T, "T.INV.2T", Distribution)
        .with_aliases(&[FunctionAlias::official("TINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_13),
    // TDIST keeps its own kernel entry: the legacy signature carries a tails
    // argument the modern names lack, so it cannot be a canonical-adapter
    // alias (mirroring BETADIST's separation).
    function!(TDists, "TDIST", Distribution).with_minimum_version(CompatibilityVersion::V0_1_13),
    // BETADIST keeps its own kernel entry: the legacy signature drops the
    // cumulative flag, so it cannot be a canonical-adapter alias.
    function!(BetaDistLegacy, "BETADIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(BetaInv, "BETA.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("BETAINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(BinomDist, "BINOM.DIST", Distribution)
        .with_aliases(&[FunctionAlias::official("BINOMDIST")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(BinomDistRange, "BINOM.DIST.RANGE", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(BinomInv, "BINOM.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("CRITBINOM")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(Gamma, "GAMMA", Distribution).with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(GammaDist, "GAMMA.DIST", Distribution)
        .with_aliases(&[FunctionAlias::official("GAMMADIST")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(GammaInv, "GAMMA.INV", Distribution)
        .with_aliases(&[FunctionAlias::official("GAMMAINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(GammaLnPrecise, "GAMMALN.PRECISE", Distribution)
        .with_aliases(&[FunctionAlias::official("GAMMALN")])
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(HypgeomDist, "HYPGEOM.DIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    // HYPGEOMDIST takes four arguments to HYPGEOM.DIST's five, so it is a
    // distinct function rather than an alias.
    function!(HypgeomDistLegacy, "HYPGEOMDIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(NegBinomDist, "NEGBINOM.DIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    // Legacy arity (3, mass only) makes NEGBINOMDIST a distinct adapter
    // kernel rather than an alias of NEGBINOM.DIST.
    function!(NegBinomDistLegacy, "NEGBINOMDIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_12),
    function!(ChiSqDist, "CHISQ.DIST", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(ChiSqDistRt, "CHISQ.DIST.RT", Distribution)
        .with_aliases(&[FunctionAlias::official("CHIDIST")])
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(ChiSqInv, "CHISQ.INV", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ChiSqInvRt, "CHISQ.INV.RT", Distribution)
        .with_aliases(&[FunctionAlias::official("CHIINV")])
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(ConfidenceNorm, "CONFIDENCE.NORM", Distribution)
        .with_aliases(&[FunctionAlias::official("CONFIDENCE")])
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(ConfidenceT, "CONFIDENCE.T", Distribution)
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(WeibullDist, "WEIBULL.DIST", Distribution)
        .with_aliases(&[FunctionAlias::official("WEIBULL")])
        .with_minimum_version(CompatibilityVersion::V0_1_22),
    function!(Db, "DB", Financial),
    function!(Ddb, "DDB", Financial).with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(Xnpv, "XNPV", Financial)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_20),
    function!(Fv, "FV", Financial),
    function!(Ipmt, "IPMT", Financial),
    function!(Irr, "IRR", Financial),
    function!(Nper, "NPER", Financial),
    function!(Npv, "NPV", Financial).with_sheet_span_policy(COLLECT_ACROSS_SHEETS),
    function!(Pmt, "PMT", Financial),
    function!(Ppmt, "PPMT", Financial),
    function!(Pv, "PV", Financial),
    function!(Rate, "RATE", Financial),
    function!(Sln, "SLN", Financial),
    function!(Syd, "SYD", Financial),
    function!(Xirr, "XIRR", Financial).in_analysis_toolpak(),
    function!(DollarDe, "DOLLARDE", FinancialAdditional).in_analysis_toolpak(),
    function!(DollarFr, "DOLLARFR", FinancialAdditional).in_analysis_toolpak(),
    function!(Effect, "EFFECT", FinancialAdditional).in_analysis_toolpak(),
    function!(FvSchedule, "FVSCHEDULE", FinancialAdditional).in_analysis_toolpak(),
    function!(IsPmt, "ISPMT", FinancialAdditional),
    function!(Mirr, "MIRR", FinancialAdditional),
    function!(Nominal, "NOMINAL", FinancialAdditional).in_analysis_toolpak(),
    function!(PDuration, "PDURATION", FinancialAdditional),
    function!(Rri, "RRI", FinancialAdditional),
    function!(AmorDegrc, "AMORDEGRC", FinancialAdditional)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(AmorLinc, "AMORLINC", FinancialAdditional)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(CumIpmt, "CUMIPMT", FinancialAdditional)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(CumPrinc, "CUMPRINC", FinancialAdditional)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Vdb, "VDB", FinancialAdditional).with_minimum_version(CompatibilityVersion::V0_1_27),
    function!(Accrint, "ACCRINT", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Accrintm, "ACCRINTM", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupDayBs, "COUPDAYBS", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupDays, "COUPDAYS", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupDaysNc, "COUPDAYSNC", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupNcd, "COUPNCD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupNum, "COUPNUM", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(CoupPcd, "COUPPCD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Disc, "DISC", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Duration, "DURATION", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(IntRate, "INTRATE", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(MDuration, "MDURATION", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(OddFPrice, "ODDFPRICE", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(OddFYield, "ODDFYIELD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(OddLPrice, "ODDLPRICE", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(OddLYield, "ODDLYIELD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Price, "PRICE", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(PriceDisc, "PRICEDISC", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(PriceMat, "PRICEMAT", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Received, "RECEIVED", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(TbillEq, "TBILLEQ", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(TbillPrice, "TBILLPRICE", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(TbillYield, "TBILLYIELD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Yield, "YIELD", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(YieldDisc, "YIELDDISC", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(YieldMat, "YIELDMAT", FixedIncome)
        .in_analysis_toolpak()
        .with_minimum_version(CompatibilityVersion::V0_1_15),
    function!(Areas, "AREAS", Areas)
        .with_dependency_kind(DependencyKind::ReferenceMetadataOnly(
            ReferenceMetadataKind::AreaCount,
        ))
        .with_sheet_span_policy(VALUE_ON_SHEET_SPAN)
        .with_minimum_version(CompatibilityVersion::V0_1_9),
];

struct RegistryIndex {
    canonical: HashMap<&'static str, &'static FunctionDescriptor>,
    accepted: HashMap<&'static str, &'static FunctionDescriptor>,
    descriptors: HashMap<FunctionId, FunctionDescriptor>,
}

fn registry_index() -> &'static RegistryIndex {
    static INDEX: OnceLock<RegistryIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut canonical = HashMap::with_capacity(DESCRIPTORS.len());
        let alias_count = DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.aliases.len())
            .sum::<usize>();
        let mut accepted = HashMap::with_capacity(DESCRIPTORS.len() + alias_count);
        let mut descriptors = HashMap::with_capacity(DESCRIPTORS.len());
        for descriptor in DESCRIPTORS {
            canonical.insert(descriptor.canonical_name, descriptor);
            accepted.insert(descriptor.canonical_name, descriptor);
            descriptors.insert(descriptor.id(), *descriptor);
            for alias in descriptor.aliases {
                accepted.insert(alias.name, descriptor);
            }
        }
        RegistryIndex {
            canonical,
            accepted,
            descriptors,
        }
    })
}

pub(super) fn callable_descriptor(callable: BuiltinCallable) -> FunctionDescriptor {
    let index = registry_index();
    let descriptor = *index
        .descriptors
        .get(&callable.0)
        .expect("BuiltinCallable descriptor ID must resolve");
    assert_eq!(descriptor.builtin_callable(), Some(callable));
    descriptor
}

pub(super) fn descriptors() -> &'static [FunctionDescriptor] {
    DESCRIPTORS
}

pub(super) fn descriptor(canonical_name: &str) -> Option<FunctionDescriptor> {
    let index = registry_index();
    index
        .canonical
        .get(canonical_name)
        .map(|descriptor| **descriptor)
}

pub(super) fn resolve(name: &str) -> Option<FunctionDescriptor> {
    let upper = uppercase_key(name);
    resolve_upper(&upper)
}

fn uppercase_key(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|byte| byte.is_ascii_lowercase()) {
        Cow::Owned(name.to_ascii_uppercase())
    } else {
        Cow::Borrowed(name)
    }
}

fn resolve_upper(upper: &str) -> Option<FunctionDescriptor> {
    let index = registry_index();
    let direct = index.accepted.get(upper).map(|descriptor| **descriptor);
    if direct.is_some() {
        return direct;
    }
    let base = strip_storage_prefixes(upper);
    if base.len() == upper.len() {
        return None;
    }
    index
        .accepted
        .get(base)
        .map(|descriptor| **descriptor)
        .filter(|descriptor| {
            matches!(
                descriptor.storage_prefix_policy(),
                StoragePrefixPolicy::ExcelNamespaces
            )
        })
}

pub(super) fn normalize_name(name: &str) -> String {
    let upper = uppercase_key(name);
    let base = strip_storage_prefixes(&upper);
    resolve_upper(&upper).map_or_else(
        || base.to_owned(),
        |descriptor| descriptor.canonical_name.to_owned(),
    )
}

fn strip_storage_prefixes(mut name: &str) -> &str {
    while let Some(stripped) = name
        .strip_prefix("_XLFN.")
        .or_else(|| name.strip_prefix("_XLUDF."))
        .or_else(|| name.strip_prefix("_XLWS."))
    {
        name = stripped;
    }
    name
}

#[cfg(test)]
mod snapshot;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use sha2::{Digest, Sha256};

    use super::*;

    #[test]
    fn registry_has_unique_canonical_ids_and_accepted_names() {
        let canonical = DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.canonical_name())
            .collect::<BTreeSet<_>>();
        assert_eq!(canonical.len(), DESCRIPTORS.len());
        let ids = DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.id())
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), DESCRIPTORS.len());

        let accepted = DESCRIPTORS
            .iter()
            .flat_map(|descriptor| {
                std::iter::once(descriptor.canonical_name())
                    .chain(descriptor.aliases().iter().map(|alias| alias.name()))
            })
            .collect::<BTreeSet<_>>();
        let accepted_count = DESCRIPTORS
            .iter()
            .map(|descriptor| 1 + descriptor.aliases().len())
            .sum::<usize>();
        assert_eq!(accepted.len(), accepted_count);
    }

    #[test]
    fn every_typed_evaluator_is_registered_exactly_once() {
        let registered = DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.evaluator())
            .collect::<BTreeSet<_>>();
        assert_eq!(registered.len(), DESCRIPTORS.len());
        assert_eq!(
            registered,
            Evaluator::all().into_iter().collect::<BTreeSet<_>>()
        );

        let registered_arrays = DESCRIPTORS
            .iter()
            .filter_map(|descriptor| descriptor.array_evaluator())
            .collect::<BTreeSet<_>>();
        let registered_array_count = DESCRIPTORS
            .iter()
            .filter(|descriptor| descriptor.array_evaluator().is_some())
            .count();
        assert_eq!(registered_arrays.len(), registered_array_count);
        assert_eq!(
            registered_arrays,
            ArrayEvaluator::all().into_iter().collect::<BTreeSet<_>>()
        );
    }

    #[test]
    fn builtin_callable_descriptors_are_total_unique_and_canonical() {
        let registered = DESCRIPTORS
            .iter()
            .filter(|descriptor| descriptor.builtin_callable().is_some())
            .copied()
            .collect::<Vec<_>>();
        let callables = registered
            .iter()
            .filter_map(|descriptor| descriptor.builtin_callable())
            .collect::<BTreeSet<_>>();
        assert_eq!(registered.len(), 8);
        assert_eq!(callables.len(), registered.len());

        for descriptor in registered {
            let callable = descriptor.builtin_callable().expect("callable descriptor");
            assert_eq!(callable_descriptor(callable), descriptor);
            assert_eq!(descriptor.canonical_name(), callable.canonical_name());
            assert!(matches!(
                descriptor.evaluator(),
                Evaluator::Aggregate(_) | Evaluator::Grouped(GroupedFunction::PercentOf)
            ));
            assert!(descriptor.aggregate_callable().is_some());
        }

        for name in ["SUM", "AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "PRODUCT"] {
            assert_eq!(
                descriptor(name).and_then(FunctionDescriptor::aggregate_callable),
                Some(AggregateCallableCapability::Unary),
                "{name}",
            );
        }
        assert_eq!(
            descriptor("PERCENTOF").and_then(FunctionDescriptor::aggregate_callable),
            Some(AggregateCallableCapability::Relative),
        );
        assert_eq!(
            descriptor("COUNTBLANK").and_then(FunctionDescriptor::aggregate_callable),
            None,
        );
    }

    #[test]
    fn v0_1_10_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_10);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "82d89225109bae0e717a81dae1fe363b52e4784667b6ca221faeae676214c1ad",
            "stable v0.1.10 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_11_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_11);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "5fbc8ef620d05c5ef3adc700be63db05435bedffdf17f8cf1dcfed4cd20e78f4",
            "stable v0.1.11 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_11_descriptors_freeze_function_families_arity_and_array_results() {
        for name in [
            "DAVERAGE", "DCOUNT", "DCOUNTA", "DGET", "DMAX", "DMIN", "DPRODUCT", "DSTDEV",
            "DSTDEVP", "DSUM", "DVAR", "DVARP",
        ] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_11,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Database(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(4), "{name}");
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["GROWTH", "LINEST", "LOGEST", "TREND"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(descriptor.minimum_version(), CompatibilityVersion::V0_1_11);
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Regression(_)),
                "{name}"
            );
            assert!((1..=4).all(|arity| descriptor.call_contract().arity().accepts(arity)));
            assert!(!descriptor.call_contract().arity().accepts(0), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(5), "{name}");
            assert!(descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["MINVERSE", "MUNIT"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(descriptor.minimum_version(), CompatibilityVersion::V0_1_11);
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Array(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(0), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(descriptor.catalog_returns_array(), "{name}");
        }

        let arabic = descriptor("ARABIC").expect("ARABIC descriptor");
        let roman = descriptor("ROMAN").expect("ROMAN descriptor");
        for descriptor in [arabic, roman] {
            assert_eq!(descriptor.minimum_version(), CompatibilityVersion::V0_1_11);
            assert!(matches!(descriptor.evaluator(), Evaluator::Roman(_)));
            assert!(!descriptor.catalog_returns_array());
        }
        assert!(arabic.call_contract().arity().accepts(1));
        assert!(!arabic.call_contract().arity().accepts(0));
        assert!(!arabic.call_contract().arity().accepts(2));
        assert!(roman.call_contract().arity().accepts(1));
        assert!(roman.call_contract().arity().accepts(2));
        assert!(!roman.call_contract().arity().accepts(0));
        assert!(!roman.call_contract().arity().accepts(3));
    }

    #[test]
    fn v0_1_12_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_12);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "35e728f672d2868cddd5f632130a0a536788360e9dcc73d5ccab3f766a11f66a",
            "stable v0.1.12 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_12_descriptors_freeze_function_families_arity_and_array_results() {
        // Six of the twenty names are aliases, so the lookup resolves accepted spellings rather
        // than canonical ones only.
        for name in [
            "BETA.DIST",
            "BETA.INV",
            "BETADIST",
            "BETAINV",
            "BINOM.DIST",
            "BINOM.DIST.RANGE",
            "BINOM.INV",
            "BINOMDIST",
            "CRITBINOM",
            "GAMMA",
            "GAMMA.DIST",
            "GAMMA.INV",
            "GAMMADIST",
            "GAMMAINV",
            "GAMMALN",
            "GAMMALN.PRECISE",
            "HYPGEOM.DIST",
            "HYPGEOMDIST",
            "NEGBINOM.DIST",
            "NEGBINOMDIST",
        ] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_12,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Distribution(_)),
                "{name}"
            );
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["GAMMA", "GAMMALN", "GAMMALN.PRECISE"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(0), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
        }

        for name in [
            "GAMMA.INV",
            "GAMMAINV",
            "BINOM.INV",
            "CRITBINOM",
            "NEGBINOMDIST",
        ] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(4), "{name}");
        }

        for name in [
            "GAMMA.DIST",
            "GAMMADIST",
            "BINOM.DIST",
            "BINOMDIST",
            "NEGBINOM.DIST",
            "HYPGEOMDIST",
        ] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(4), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(5), "{name}");
        }

        let binom_dist_range = resolve("BINOM.DIST.RANGE").expect("BINOM.DIST.RANGE descriptor");
        assert!((3..=4).all(|arity| binom_dist_range.call_contract().arity().accepts(arity)));
        assert!(!binom_dist_range.call_contract().arity().accepts(2));
        assert!(!binom_dist_range.call_contract().arity().accepts(5));

        let beta_dist = resolve("BETA.DIST").expect("BETA.DIST descriptor");
        assert!((4..=6).all(|arity| beta_dist.call_contract().arity().accepts(arity)));
        assert!(!beta_dist.call_contract().arity().accepts(3));
        assert!(!beta_dist.call_contract().arity().accepts(7));

        for name in ["BETA.INV", "BETAINV", "BETADIST"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(
                (3..=5).all(|arity| descriptor.call_contract().arity().accepts(arity)),
                "{name}",
            );
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(6), "{name}");
        }

        let hypgeom_dist = resolve("HYPGEOM.DIST").expect("HYPGEOM.DIST descriptor");
        assert!(hypgeom_dist.call_contract().arity().accepts(5));
        assert!(!hypgeom_dist.call_contract().arity().accepts(4));
        assert!(!hypgeom_dist.call_contract().arity().accepts(6));
    }

    #[test]
    fn v0_1_13_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_13);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "a13cdf6e6147111809c21e47df425289d310a9c6408f9453ffd1d1493ec67a23",
            "stable v0.1.13 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_14_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_14);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "614f67103bfe4ebd94c6ef419d9b149bb377508f546379eba4d4872792dd2f02",
            "stable v0.1.14 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_16_semantic_registry_is_byte_exact() {
        let snapshot = super::snapshot::stable_semantic_snapshot(CompatibilityVersion::V0_1_16);
        let mut digest = Sha256::new();
        digest.update(snapshot.as_bytes());
        let actual = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            actual, "6cfdd582826390bb521d5b89a58cda9a29d0d3e4c027b4bfed561b0a20e9a540",
            "stable v0.1.16 semantic snapshot changed:\n{snapshot}",
        );
    }

    #[test]
    fn v0_1_27_descriptors_freeze_function_families_arity_and_array_results() {
        for name in ["KURT", "SKEW", "SKEW.P"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::StatisticalAdditional(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(descriptor.call_contract().arity().accepts(255), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(0), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(256), "{name}");
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["FREQUENCY", "MODE.MULT"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Array(_)),
                "{name}"
            );
            assert_eq!(
                descriptor.result_kind(),
                FunctionResultKind::Array,
                "{name}"
            );
            assert!(descriptor.catalog_returns_array(), "{name}");
        }
        let frequency = descriptor("FREQUENCY").expect("FREQUENCY descriptor");
        assert!(frequency.call_contract().arity().accepts(2));
        assert!(!frequency.call_contract().arity().accepts(1));
        assert!(!frequency.call_contract().arity().accepts(3));
        let mode_mult = descriptor("MODE.MULT").expect("MODE.MULT descriptor");
        assert!(mode_mult.call_contract().arity().accepts(1));
        assert!(mode_mult.call_contract().arity().accepts(255));
        assert!(!mode_mult.call_contract().arity().accepts(0));

        // CHITEST and CHIINV are aliases, so the lookup resolves accepted spellings.
        for name in [
            "CHISQ.TEST",
            "CHITEST",
            "CHISQ.INV",
            "CHISQ.INV.RT",
            "CHIINV",
        ] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}",
            );
            assert!(
                matches!(
                    descriptor.evaluator(),
                    Evaluator::Distribution(_) | Evaluator::Statistical(_)
                ),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["AMORDEGRC", "AMORLINC"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(6), "{name}");
            assert!(descriptor.call_contract().arity().accepts(7), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(5), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(8), "{name}");
        }
        for name in ["AMORDEGRC", "AMORLINC", "CUMIPMT", "CUMPRINC", "VDB"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::FinancialAdditional(_)),
                "{name}"
            );
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }
        for name in ["CUMIPMT", "CUMPRINC"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(6), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(5), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(7), "{name}");
        }
        let vdb = descriptor("VDB").expect("VDB descriptor");
        assert!((5..=7).all(|arity| vdb.call_contract().arity().accepts(arity)));
        assert!(!vdb.call_contract().arity().accepts(4));
        assert!(!vdb.call_contract().arity().accepts(8));

        for name in ["BAHTTEXT", "ENCODEURL"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}"
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::TextAdditional(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        let filter_xml = descriptor("FILTERXML").expect("FILTERXML descriptor");
        assert_eq!(filter_xml.minimum_version(), CompatibilityVersion::V0_1_27);
        assert!(matches!(filter_xml.evaluator(), Evaluator::ModernText(_)));
        assert!(filter_xml.call_contract().arity().accepts(2));
        assert!(!filter_xml.call_contract().arity().accepts(1));
        assert!(!filter_xml.call_contract().arity().accepts(3));
        assert!(filter_xml.catalog_returns_array());

        let cell = descriptor("CELL").expect("CELL descriptor");
        assert_eq!(cell.minimum_version(), CompatibilityVersion::V0_1_27);
        assert!(matches!(cell.evaluator(), Evaluator::Information(_)));
        assert!((1..=2).all(|arity| cell.call_contract().arity().accepts(arity)));
        assert!(!cell.call_contract().arity().accepts(0));
        assert!(!cell.call_contract().arity().accepts(3));
        assert!(!cell.catalog_returns_array());

        for name in [
            "IMCOS", "IMCOSH", "IMCOT", "IMCSC", "IMCSCH", "IMSEC", "IMSECH", "IMSIN", "IMSINH",
            "IMTAN",
        ] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_27,
                "{name}",
            );
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Engineering(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(0), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }
    }

    #[test]
    fn v0_1_26_random_descriptors_read_the_seed_input() {
        for name in ["RAND", "RANDBETWEEN", "RANDARRAY"] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_26,
                "{name}",
            );
            assert_eq!(descriptor.volatility(), Volatility::Random, "{name}");
            assert_eq!(
                descriptor.storage_prefix_policy(),
                StoragePrefixPolicy::ExcelNamespaces,
                "{name}",
            );
        }

        let rand = descriptor("RAND").expect("RAND descriptor");
        assert!(rand.call_contract().arity().accepts(0));
        assert!(!rand.call_contract().arity().accepts(1));
        assert!(!rand.catalog_returns_array());

        let randbetween = descriptor("RANDBETWEEN").expect("RANDBETWEEN descriptor");
        assert!(randbetween.call_contract().arity().accepts(2));
        assert!(!randbetween.call_contract().arity().accepts(1));
        assert!(!randbetween.call_contract().arity().accepts(3));
        assert!(!randbetween.catalog_returns_array());

        let randarray = descriptor("RANDARRAY").expect("RANDARRAY descriptor");
        assert!((0..=5).all(|arity| randarray.call_contract().arity().accepts(arity)));
        assert!(!randarray.call_contract().arity().accepts(6));
        assert!(randarray.catalog_returns_array());
        assert_eq!(randarray.result_kind(), FunctionResultKind::Array);
    }

    #[test]
    fn v0_1_13_descriptors_freeze_function_families_arity_and_array_results() {
        // Six of the twenty names are aliases (FDIST, FINV, FTEST, TINV, TTEST,
        // ZTEST), so the lookup resolves accepted spellings rather than
        // canonical ones only. TDIST is a kernel with its own tails argument,
        // not an alias (mirroring BETADIST's separation).
        for name in [
            "F.DIST",
            "F.DIST.RT",
            "FDIST",
            "F.INV",
            "F.INV.RT",
            "FINV",
            "F.TEST",
            "FTEST",
            "T.DIST",
            "T.DIST.RT",
            "T.DIST.2T",
            "T.INV",
            "T.INV.2T",
            "TINV",
            "T.TEST",
            "TTEST",
            "TDIST",
            "Z.TEST",
            "ZTEST",
            "COVARIANCE.S",
        ] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_13,
                "{name}",
            );
            assert!(
                matches!(
                    descriptor.evaluator(),
                    Evaluator::Distribution(_) | Evaluator::Statistical(_)
                ),
                "{name}"
            );
            assert!(!descriptor.catalog_returns_array(), "{name}");
        }

        for name in ["COVARIANCE.S", "F.TEST", "FTEST"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Statistical(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(3), "{name}");
        }

        // T.TEST takes its tails and type selectors after the two arrays.
        for name in ["T.TEST", "TTEST"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Statistical(_)),
                "{name}"
            );
            assert!(descriptor.call_contract().arity().accepts(4), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(5), "{name}");
        }

        for name in ["Z.TEST", "ZTEST"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(
                matches!(descriptor.evaluator(), Evaluator::Statistical(_)),
                "{name}"
            );
            assert!((2..=3).all(|arity| descriptor.call_contract().arity().accepts(arity)));
            assert!(!descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(4), "{name}");
        }

        let f_dist = resolve("F.DIST").expect("F.DIST descriptor");
        assert!(matches!(f_dist.evaluator(), Evaluator::Distribution(_)));
        assert!(f_dist.call_contract().arity().accepts(4));
        assert!(!f_dist.call_contract().arity().accepts(3));
        assert!(!f_dist.call_contract().arity().accepts(5));

        for name in ["F.DIST.RT", "FDIST", "F.INV", "FINV"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(4), "{name}");
        }

        for name in ["T.DIST", "TDIST"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(3), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(4), "{name}");
        }

        for name in ["T.DIST.RT", "T.DIST.2T", "T.INV", "T.INV.2T", "TINV"] {
            let descriptor = resolve(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert!(descriptor.call_contract().arity().accepts(2), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(1), "{name}");
            assert!(!descriptor.call_contract().arity().accepts(3), "{name}");
        }
    }

    #[test]
    fn storage_and_legacy_spellings_resolve_to_canonical_descriptors() {
        assert_eq!(normalize_name("_xlfn._xlws.FILTER"), "FILTER");
        assert_eq!(normalize_name("_xludf._xlfn.COVAR"), "COVARIANCE.P");
        assert_eq!(normalize_name("_XLWS._XLUDF._XLFN.SUM"), "SUM");
        assert_eq!(
            resolve("areas").map(FunctionDescriptor::id),
            descriptor("AREAS").map(FunctionDescriptor::id)
        );
        assert_eq!(normalize_name("_xlfn.MYSTERY"), "MYSTERY");
    }

    #[test]
    fn descriptors_expose_migrated_behavior_flags() {
        let areas = descriptor("AREAS").expect("AREAS descriptor");
        assert_eq!(areas.canonical_name(), "AREAS");
        assert_eq!(areas.evaluator(), Evaluator::Areas);
        assert!(areas.call_contract().arity().accepts(1));
        assert!(!areas.call_contract().arity().accepts(0));
        assert_eq!(areas.result_kind(), FunctionResultKind::Scalar);
        assert_eq!(areas.minimum_version(), CompatibilityVersion::V0_1_9);
        assert_eq!(
            areas.storage_prefix_policy(),
            StoragePrefixPolicy::ExcelNamespaces
        );
        assert_eq!(
            areas.dependency_kind(),
            DependencyKind::ReferenceMetadataOnly(ReferenceMetadataKind::AreaCount)
        );

        let covariance = descriptor("COVARIANCE.P").expect("COVARIANCE.P descriptor");
        let alias = covariance.aliases()[0];
        assert_eq!(alias.name(), "COVAR");
        assert_eq!(alias.adapter(), AliasAdapter::Canonical);
        assert!(alias.is_official());
        assert_eq!(
            resolve("COVAR").map(FunctionDescriptor::id),
            Some(covariance.id())
        );

        for name in [
            "SUM", "AVERAGE", "AVERAGEA", "COUNT", "COUNTA", "MAX", "MAXA", "MIN", "MINA",
            "PRODUCT", "STDEV.P", "STDEV.S", "VAR.P", "VAR.S",
        ] {
            assert_eq!(
                resolve(name).map(FunctionDescriptor::sheet_span_policy),
                Some(SheetSpanPolicy::CollectAcrossSheets),
                "{name}",
            );
        }
        for alias in ["STDEV", "STDEVP", "VAR", "VARP"] {
            assert_eq!(
                resolve(alias).map(FunctionDescriptor::sheet_span_policy),
                Some(SheetSpanPolicy::CollectAcrossSheets),
                "{alias}",
            );
        }

        let is_omitted = descriptor("ISOMITTED").expect("ISOMITTED descriptor");
        assert_eq!(is_omitted.result_kind(), FunctionResultKind::Scalar);
        assert!(is_omitted.catalog_returns_array());
        let lambda = descriptor("LAMBDA").expect("LAMBDA descriptor");
        assert_eq!(lambda.result_kind(), FunctionResultKind::Callable);
        assert!(lambda.catalog_returns_array());
        let let_function = descriptor("LET").expect("LET descriptor");
        assert_eq!(let_function.result_kind(), FunctionResultKind::Contextual);
        assert!(let_function.catalog_returns_array());

        for name in [
            "EXPAND",
            "SORTBY",
            "TOCOL",
            "TOROW",
            "TRIMRANGE",
            "WRAPCOLS",
            "WRAPROWS",
        ] {
            let descriptor = descriptor(name).unwrap_or_else(|| panic!("{name} descriptor"));
            assert_eq!(
                descriptor.minimum_version(),
                CompatibilityVersion::V0_1_10,
                "{name}",
            );
            assert_eq!(
                descriptor.result_kind(),
                FunctionResultKind::Array,
                "{name}"
            );
            assert!(descriptor.catalog_returns_array(), "{name}");
        }
    }
}
