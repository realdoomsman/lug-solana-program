use anchor_lang::prelude::*;

#[error_code]
pub enum VouchError {
    #[msg("math overflow")]
    MathOverflow,
    #[msg("signer lacks the required role")]
    Unauthorized,
    #[msg("parameter outside hard-coded bounds")]
    ParamOutOfBounds,
    #[msg("scope is paused")]
    Paused,
    #[msg("protocol is winding down")]
    WindDown,
    #[msg("pause scope or duration not allowed")]
    BadPause,
    #[msg("outside LP deposits are disabled")]
    OutsideLpDisabled,
    #[msg("amount must be greater than zero")]
    ZeroAmount,
    #[msg("insufficient shares")]
    InsufficientShares,
    #[msg("insufficient free liquidity")]
    InsufficientLiquidity,
    #[msg("withdraw request out of order")]
    QueueOrder,
    #[msg("cooldown not finished")]
    Cooldown,
    #[msg("utilization too high")]
    UtilizationTooHigh,
    #[msg("account is not owned by the expected program")]
    BadOwner,
    #[msg("account discriminator mismatch")]
    BadDiscriminator,
    #[msg("account address mismatch")]
    BadAddress,
    #[msg("account data too short")]
    AccountTooShort,
    #[msg("pool is not the canonical PumpSwap pool")]
    NotCanonicalPool,
    #[msg("quote mint must be WSOL")]
    QuoteNotWsol,
    #[msg("mint is not eligible collateral")]
    IneligibleMint,
    #[msg("token-2022 extension not on the allowlist")]
    BadExtension,
    #[msg("mint extension set changed since listing")]
    FingerprintChanged,
    #[msg("mint or freeze authority present")]
    AuthorityPresent,
    #[msg("mayhem-mode coins are ineligible")]
    MayhemIneligible,
    #[msg("cashback coins are ineligible")]
    CashbackIneligible,
    #[msg("the $LUG mint can never be collateral")]
    VouchMintForbidden,
    #[msg("pool real SOL reserve below the gate")]
    ReserveTooLow,
    #[msg("seller accounts are missing or invalid")]
    BadSellerAccounts,
    #[msg("bonding curve is not complete")]
    CurveNotComplete,
    #[msg("market is not active")]
    MarketNotActive,
    #[msg("market borrow hold active")]
    BorrowHold,
    #[msg("pool reserve gate not held (R below 150 SOL on the last observations)")]
    NotSeasoned,
    #[msg("unused: the coin-age gate was removed (owner spec 2026-12-14); kept so later error codes do not move")]
    TooYoung,
    #[msg("oracle observation stale")]
    StaleOracle,
    #[msg("spot deviates from TWAP")]
    SpotTwapDeviation,
    #[msg("loan exceeds borrow limit")]
    BorrowLimit,
    #[msg("debt cap exceeded")]
    DebtCap,
    #[msg("collateral cap exceeded")]
    CollateralCap,
    #[msg("wallet cap exceeded")]
    WalletCap,
    #[msg("per-loan cap exceeded")]
    LoanCap,
    #[msg("hourly growth window exceeded")]
    GrowthWindow,
    #[msg("book cap exceeded")]
    BookCap,
    #[msg("junior tranche below minimum")]
    JuniorTooSmall,
    #[msg("withdrawal queue has priority")]
    QueuePriority,
    #[msg("term not allowed")]
    BadTerm,
    #[msg("principal below minimum")]
    PrincipalTooSmall,
    #[msg("insider share makes coin ineligible")]
    InsiderIneligible,
    #[msg("wallet is blocked for this market")]
    WalletBlocked,
    #[msg("no collateral received")]
    NoCollateral,
    #[msg("loan status does not allow this")]
    BadLoanStatus,
    #[msg("loan still has debt")]
    DebtOutstanding,
    #[msg("loan is healthy")]
    Healthy,
    #[msg("liquidation must land in a later slot than the flag")]
    SameSlot,
    #[msg("no prior-slot confirmation")]
    NotConfirmed,
    #[msg("amount not sellable against pool reserves")]
    NotSellable,
    #[msg("sale proceeds below minimum")]
    Slippage,
    #[msg("seller token accounts dirty after sale")]
    SellerDirty,
    #[msg("buyback fee recipient not in GlobalConfig")]
    BadBuybackRecipient,
    #[msg("auction not allowed yet")]
    AuctionNotReady,
    #[msg("auction price above bidder limit")]
    AuctionPrice,
    #[msg("protection rule invalid")]
    BadProtection,
    #[msg("protection rule not armed or not triggered")]
    ProtectionNotTriggered,
    #[msg("tighten-only role cannot loosen")]
    NotTightening,
    #[msg("raise limited to 2x per 24h")]
    RaiseLimit,
    #[msg("pump venue disabled")]
    VenueDisabled,
    #[msg("fee route check failed")]
    FeeRouteInvalid,
    #[msg("backing withdrawal exceeds free backing")]
    BackingLocked,
    #[msg("market still has exposure")]
    MarketBusy,
    #[msg("junior tranche wiped; position void")]
    JuniorEpoch,
    #[msg("too many markets in one crank")]
    TooManyMarkets,
    #[msg("invariant violated")]
    Invariant,
    #[msg("dislocation budget for TWAP-confirmed sales used up in this window")]
    DislocationBudget,
    #[msg("market collateral above the manipulation cap")]
    ManipulationCap,
    #[msg("oracle account needs migrate_oracle")]
    OracleNotMigrated,
    #[msg("not in wind-down distribution")]
    NotDistributing,
    #[msg("sale-time manipulation cap for this market used up in this window")]
    SaleCap,
    #[msg("more than 1% of the pool's LP is outstanding")]
    LpNotLocked,
    #[msg("self-repay would raise the loan's LTV")]
    SelfRepayRaisesLtv,
    #[msg("wind-down: the treasury is returned last (debt and insurance must be 0)")]
    TreasuryLast,
    #[msg("open loans: LT/LT_full may only rise and the tier cannot change")]
    LiveLoanTerms,
    #[msg("Diamond is not enabled for this market")]
    DiamondDisabled,
    #[msg("Diamond is offered on L1 markets only")]
    DiamondTier,
    #[msg("Diamond book cap (share of pool capital, or 2 × insurance) reached")]
    DiamondBookCap,
    #[msg("upfront fee above the borrower's max_fee")]
    DiamondFee,
    #[msg("loan not past maturity plus grace")]
    NotMatured,
    #[msg("default slices are spaced per market")]
    SliceSpacing,
    #[msg("dislocation brake: spot too far under the stable TWAP")]
    DislocationBrake,
    #[msg("Diamond floor: no forced sale below the price that pays the remaining payoff")]
    DiamondFloor,
    #[msg("the final Diamond auction round is over: settle to surrender the lot")]
    AuctionOver,
    #[msg("take-profit must be ≥ 2% above and stop-loss ≥ 2% below the current price")]
    ProtectionTriggerTooClose,
    #[msg("young-coin loans need room in the FreshBudget: young debt after the loan exceeds it")]
    FreshBudget,
}
